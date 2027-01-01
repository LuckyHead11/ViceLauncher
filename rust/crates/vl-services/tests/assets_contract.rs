use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vl_services::assets::AssetLayout;
use vl_services::catalog::load_catalog;

fn temp_dir(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("vl-services-{tag}-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

const RUNNERS: &str = if cfg!(target_os = "macos") {
    "runners-macos.json"
} else {
    "runners.json"
};

#[test]
fn discovery_from_dev_tree_loads_canonical_catalogue() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let layout = AssetLayout::discover(manifest).expect("repo layout should be discovered");
    let repo_root = manifest.join("../../..");
    assert_eq!(
        fs::canonicalize(layout.root()).unwrap(),
        fs::canonicalize(&repo_root).unwrap()
    );

    let recipe_files = fs::read_dir(repo_root.join("Recipes"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .count();
    let catalog = load_catalog(&layout).unwrap();
    assert_eq!(catalog.recipes.len(), recipe_files);
    assert_eq!(
        catalog.runners.len(),
        17 + if cfg!(target_os = "macos") { 3 } else { 0 }
    );
    assert!(
        catalog
            .runners
            .iter()
            .any(|runner| runner.id == "larp-more-better")
    );
    assert!(catalog.recipes.iter().any(|recipe| recipe.id == "_generic"));
    assert!(catalog.runners.iter().all(|runner| !runner.id.is_empty()));
}

#[test]
fn packaged_data_layout_and_bom_are_supported() {
    let root = temp_dir("packaged");
    let recipes = root.join("Data").join("Recipes");
    fs::create_dir_all(&recipes).unwrap();
    fs::write(
        recipes.join("one.json"),
        "\u{feff}{\"id\":\"one\",\"repo\":\"a/b\"}",
    )
    .unwrap();
    fs::write(
        root.join("Data").join(RUNNERS),
        "\u{feff}[{\"id\":\"one\",\"name\":\"One\"}]",
    )
    .unwrap();

    let layout = AssetLayout::from_root(&root);
    assert_eq!(layout.recipes_dir(), root.join("Data").join("Recipes"));
    assert_eq!(layout.runners_file(), root.join("Data").join(RUNNERS));
    assert_eq!(layout.data_dir(), root.join("Data"));

    let catalog = load_catalog(&layout).unwrap();
    assert_eq!(catalog.recipes.len(), 1);
    assert_eq!(catalog.recipes[0].id, "one");
    assert_eq!(catalog.runners.len(), 1);
    assert_eq!(catalog.runners[0].id, "one");
    assert_eq!(catalog.runners[0].name, "One");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn missing_recipes_error_names_the_path() {
    let root = temp_dir("no-recipes");
    fs::write(root.join("runners.json"), "[]").unwrap();
    let layout = AssetLayout::from_root(&root);
    let error = load_catalog(&layout).unwrap_err().to_string();
    assert!(error.contains("Recipes"), "{error}");
    assert!(error.contains(&root.display().to_string()), "{error}");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn missing_runners_error_names_the_path() {
    let root = temp_dir("no-runners");
    fs::create_dir_all(root.join("Recipes")).unwrap();
    fs::write(
        root.join("Recipes").join("one.json"),
        r#"{"id":"one","repo":"a/b"}"#,
    )
    .unwrap();
    let layout = AssetLayout::from_root(&root);
    let error = load_catalog(&layout).unwrap_err().to_string();
    assert!(error.contains(RUNNERS), "{error}");
    assert!(error.contains(&root.display().to_string()), "{error}");
    let _ = fs::remove_dir_all(root);
}
