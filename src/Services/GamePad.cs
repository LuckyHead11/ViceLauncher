using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace ViceLauncher.Services;

/// <summary>
/// A connected controller drives the same keys the keyboard does: the d-pad and left stick move,
/// A is Enter, B is Escape, Y is Tab, X is Space, the shoulders page up and down. XInput keeps the
/// mapping identical on a Steam Deck's controller, an Xbox pad and a DualSense in XInput mode.
/// </summary>
public static class GamePad
{
    [StructLayout(LayoutKind.Sequential)]
    private struct XInputGamepad
    {
        public ushort Buttons;
        public byte LeftTrigger;
        public byte RightTrigger;
        public short LeftX;
        public short LeftY;
        public short RightX;
        public short RightY;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XInputState
    {
        public uint Packet;
        public XInputGamepad Pad;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XInputKeystroke
    {
        public ushort VirtualKey;
        public ushort Unicode;
        public ushort Flags;
        public byte UserIndex;
        public byte HidCode;
    }

    [DllImport("xinput1_4.dll", EntryPoint = "XInputGetState")]
    private static extern uint Get14(uint index, out XInputState state);

    [DllImport("xinput1_4.dll", EntryPoint = "XInputGetKeystroke")]
    private static extern uint GetKeystroke(uint index, uint flags, out XInputKeystroke stroke);

    [DllImport("xinput9_1_0.dll", EntryPoint = "XInputGetState")]
    private static extern uint Get910(uint index, out XInputState state);

    private const ushort Up = 0x0001, Down = 0x0002, Left = 0x0004, Right = 0x0008;
    private const ushort Menu = 0x0010, Back = 0x0020;
    private const ushort LeftShoulder = 0x0100, RightShoulder = 0x0200;
    private const ushort A = 0x1000, B = 0x2000, X = 0x4000, Y = 0x8000;

    // A third of the stick's travel to start, a fifth to let go: a light push moves, a resting
    // stick never does. The gap is the hysteresis that keeps it from flickering at the edge.
    private const short Press = 10000;
    private const short Release = 6000;

    private static DispatcherTimer? _timer;
    private static ushort _previous;
    private static bool _use14 = true;
    private static Key? _heldDirection;
    private static DateTime _nextRepeat;
    private static DateTime _nextScroll;

    /// <summary>The first press a direction gives, before it starts repeating.</summary>
    private static readonly TimeSpan FirstDelay = TimeSpan.FromMilliseconds(350);

    /// <summary>How fast a held direction keeps moving, slow enough to land on a row.</summary>
    private static readonly TimeSpan RepeatDelay = TimeSpan.FromMilliseconds(110);

    public static bool Running => _timer is not null;

    /// <summary>True while a pad answers on an XInput slot; the window shows its keys when it is.</summary>
    public static bool Connected { get; private set; }

    /// <summary>True while the pad is the last thing the player touched, not the keyboard or mouse.</summary>
    public static bool InUse { get; private set; }

    /// <summary>True while this class is feeding a key to the window, so it is not taken for typing.</summary>
    public static bool Injecting { get; private set; }

    /// <summary>Raised when a pad connects or disconnects, so the window can show or hide the hint bar.</summary>
    public static event Action<bool>? ConnectionChanged;

    /// <summary>Raised when the pad takes over or hands back the input, for the hint bar and the ring.</summary>
    public static event Action<bool>? InUseChanged;

    /// <summary>The player used the keyboard or mouse: the pad hints step aside until it moves again.</summary>
    public static void MarkUserInput() => SetInUse(false);

    public static void Start()
    {
        if (_timer is not null || Application.Current is null) return;
        _timer = new DispatcherTimer(DispatcherPriority.Input)
        {
            Interval = TimeSpan.FromMilliseconds(33)
        };
        _timer.Tick += (_, _) => Poll();
        _timer.Start();
    }

    public static void Stop()
    {
        _timer?.Stop();
        _timer = null;
        _previous = 0;
        _heldDirection = null;
        SetConnected(false);
    }    private static void SetConnected(bool connected)
    {
        if (Connected == connected) return;
        Connected = connected;
        if (!connected) SetInUse(false);
        else SetInUse(true);
        ConnectionChanged?.Invoke(connected);
    }

    private static void SetInUse(bool inUse)
    {
        if (InUse == inUse) return;
        InUse = inUse;
        InUseChanged?.Invoke(inUse);
    }

    private static void Poll()
    {
        var pad = Read();
        SetConnected(pad is not null);

        // A pad held while another window is in front must not drive this one.
        if (Application.Current is null || !Application.Current.Windows.OfType<Window>().Any(w => w.IsActive))
        {
            _previous = 0;
            _heldDirection = null;
            return;
        }
        // Guide and the Share button are not in XInput's button mask; the keystroke queue is the
        // only place they appear. Any stroke is pad activity, even when no action is mapped.
        if (AnyKeystroke()) SetInUse(true);
        if (pad is null)
        {
            _previous = 0;
            _heldDirection = null;
            return;
        }
        var state = pad.Value;
        // Any pad activity brings the pad hints and the ring back, even a button with no mapping
        // (Guide, a stick click) or the right stick. A keyboard or mouse hides them again.
        if (state.Buttons != 0 || Math.Abs(state.LeftX) > Release || Math.Abs(state.LeftY) > Release
            || Math.Abs(state.RightX) > Release || Math.Abs(state.RightY) > Release
            || state.LeftTrigger > 20 || state.RightTrigger > 20)
            SetInUse(true);
        var directions = DirectionKeys(state);
        var buttons = ButtonKeys(state);

        foreach (var key in buttons) Send(key);

        // Directions repeat while held: one press at once, then after a short delay.
        var direction = directions.FirstOrDefault();
        if (direction == Key.None)
        {
            _heldDirection = null;
        }
        else if (direction != _heldDirection)
        {
            _heldDirection = direction;
            _nextRepeat = DateTime.UtcNow.Add(FirstDelay);
            Send(direction);
        }
        else if (DateTime.UtcNow >= _nextRepeat)
        {
            _nextRepeat = DateTime.UtcNow.Add(RepeatDelay);
            Send(direction);
        }

        _previous = state.Buttons;

        // The right stick and the triggers scroll the page under the focus, so a long settings
        // page or a list of sessions moves without leaving the control that has the ring.
        var scroll = 0;
        if (state.RightY > Press || state.RightTrigger > 120) scroll = -72;   // stick up, right trigger
        else if (state.RightY < -Press || state.LeftTrigger > 120) scroll = 72; // stick down, left trigger
        if (scroll != 0 && DateTime.UtcNow >= _nextScroll)
        {
            _nextScroll = DateTime.UtcNow.Add(RepeatDelay);
            ScrollActive(scroll);
        }
    }

    /// <summary>Scrolls the active window's focused area (or its largest scroller) by one nudge.</summary>
    private static void ScrollActive(int delta)
    {
        var window = Application.Current?.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive);
        if (window is null) return;
        var viewer = Scroller(Keyboard.FocusedElement as DependencyObject) ?? FindScroller(window);
        if (viewer is null) return;
        var target = Math.Max(0, Math.Min(viewer.ScrollableHeight, viewer.VerticalOffset + delta));
        viewer.ScrollToVerticalOffset(target);
    }

    private static ScrollViewer? FindScroller(DependencyObject root)
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is ScrollViewer viewer) return viewer;
            if (FindScroller(child) is { } nested) return nested;
        }
        return null;
    }

    private static ScrollViewer? Scroller(DependencyObject? node)
    {
        while (node is not null)
        {
            if (node is ScrollViewer viewer) return viewer;
            node = node is Visual ? VisualTreeHelper.GetParent(node) : LogicalTreeHelper.GetParent(node);
        }
        return null;
    }

    /// <summary>True when XInput has any keystroke queued: Guide, Share, or a mapped button.</summary>
    private static bool AnyKeystroke()
    {
        try
        {
            return GetKeystroke(0xFF, 0, out _) == 0;
        }
        catch (DllNotFoundException) { return false; }
        catch (EntryPointNotFoundException) { return false; }
    }

    private static XInputGamepad? Read()
    {
        for (uint i = 0; i < 4; i++)
        {
            uint result;
            XInputState state;
            try
            {
                result = _use14 ? Get14(i, out state) : Get910(i, out state);
            }
            catch (DllNotFoundException)
            {
                if (!_use14) return null;
                _use14 = false;
                i--;
                continue;
            }
            catch (EntryPointNotFoundException)
            {
                if (!_use14) return null;
                _use14 = false;
                i--;
                continue;
            }
            if (result == 0) return state.Pad;
        }
        return null;
    }

    /// <summary>The direction a d-pad button or the left stick asks for, if any.</summary>
    private static IEnumerable<Key> DirectionKeys(XInputGamepad pad)
    {
        // The d-pad wins, and a stick pushed diagonally moves one way: its dominant axis. Two
        // directions at once used to make the ring jump between rows and columns.
        if ((pad.Buttons & Up) != 0) yield return Key.Up;
        else if ((pad.Buttons & Down) != 0) yield return Key.Down;
        else if ((pad.Buttons & Left) != 0) yield return Key.Left;
        else if ((pad.Buttons & Right) != 0) yield return Key.Right;
        else if (Math.Abs(pad.LeftX) > Math.Abs(pad.LeftY))
        {
            if (pad.LeftX > Press) yield return Key.Right;
            else if (pad.LeftX < -Press) yield return Key.Left;
        }
        else
        {
            if (pad.LeftY > Press) yield return Key.Up;
            else if (pad.LeftY < -Press) yield return Key.Down;
        }
    }

    /// <summary>The keys for buttons that went down since the previous poll, not held ones.</summary>
    private static IEnumerable<Key> ButtonKeys(XInputGamepad pad)
    {
        var pressed = (ushort)(pad.Buttons & ~_previous);
        var keys = new List<Key>();
        if ((pressed & A) != 0) keys.Add(Key.Enter);
        if ((pressed & B) != 0) keys.Add(Key.Escape);
        if ((pressed & X) != 0) keys.Add(Key.Space);
        if ((pressed & Y) != 0) keys.Add(Key.Tab);
        if ((pressed & LeftShoulder) != 0) keys.Add(Key.PageUp);
        if ((pressed & RightShoulder) != 0) keys.Add(Key.PageDown);
        if ((pressed & Menu) != 0) keys.Add(Key.Apps);
        // The View/Back button is a second Back, like B; it used to be an undocumented Tab.
        if ((pressed & Back) != 0) keys.Add(Key.Escape);
        return keys;
    }

    /// <summary>Maps one poll to the keys it should deliver; exposed for the self-test.</summary>
    public static IReadOnlyList<Key> MapForTest(ushort previous, ushort buttons, short leftX, short leftY)
    {
        var saved = _previous;
        _previous = previous;
        var pad = new XInputGamepad { Buttons = buttons, LeftX = leftX, LeftY = leftY };
        var keys = ButtonKeys(pad).Concat(DirectionKeys(pad)).ToList();
        _previous = saved;
        return keys;
    }

    /// <summary>Feeds one key as the pad would, so the navigation can be tested headlessly.</summary>
    public static void Simulate(Key key) => Send(key);

    private static void Send(Key key)
    {
        var device = Keyboard.PrimaryDevice;
        if (device is null) return;
        var focused = Keyboard.FocusedElement as Visual;
        var window = Application.Current?.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive)
                     ?? Application.Current?.MainWindow;
        var source = (focused is not null ? PresentationSource.FromVisual(focused) : null)
                     ?? (window is not null ? PresentationSource.FromVisual(window) : null);
        if (source is null) return;

        SetInUse(true);
        Injecting = true;
        try
        {
            // Real keyboard input tunnels Preview first, then bubbles the key itself. Sending only
            // KeyDown skipped the window's PreviewKeyDown handler, so the pad's keys did nothing
            // there: every navigation rule in the launcher lives in that handler.
            var preview = new KeyEventArgs(device, source, Environment.TickCount, key)
            {
                RoutedEvent = Keyboard.PreviewKeyDownEvent
            };
            InputManager.Current.ProcessInput(preview);

            if (!preview.Handled)
            {
                var down = new KeyEventArgs(device, source, Environment.TickCount, key)
                {
                    RoutedEvent = Keyboard.KeyDownEvent
                };
                InputManager.Current.ProcessInput(down);
            }

            var previewUp = new KeyEventArgs(device, source, Environment.TickCount, key)
            {
                RoutedEvent = Keyboard.PreviewKeyUpEvent
            };
            InputManager.Current.ProcessInput(previewUp);
            if (!previewUp.Handled)
            {
                var up = new KeyEventArgs(device, source, Environment.TickCount, key)
                {
                    RoutedEvent = Keyboard.KeyUpEvent
                };
                InputManager.Current.ProcessInput(up);
            }
        }
        finally
        {
            Injecting = false;
        }
    }
}
