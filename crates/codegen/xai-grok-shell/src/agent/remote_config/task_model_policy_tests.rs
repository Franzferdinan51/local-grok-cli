use super::*;

fn snapshot(families: &[Option<&str>]) -> TaskModelCatalogSnapshot {
    TaskModelCatalogSnapshot {
        eligible: families
            .iter()
            .enumerate()
            .map(|(index, family)| EligibleTaskModel {
                id: format!("model-{index}"),
                model_family: family.map(str::to_owned),
            })
            .collect(),
        authority: CatalogAuthority::Complete,
    }
}

#[test]
fn selection_is_hidden_only_for_an_enabled_all_xai_catalog() {
    let all_xai = || snapshot(&[Some("xai"), Some("xai")]);
    assert_eq!(
        TaskModelSelection::Inherited,
        resolve_presentation(true, false, all_xai()).selection
    );
    assert_eq!(
        TaskModelSelection::Selectable,
        resolve_presentation(true, false, snapshot(&[Some("xai"), None])).selection
    );
    assert_eq!(
        TaskModelSelection::Selectable,
        resolve_presentation(false, false, all_xai()).selection
    );
    let mut provisional = all_xai();
    provisional.authority = CatalogAuthority::Provisional;
    assert_eq!(
        TaskModelSelection::Selectable,
        resolve_presentation(true, false, provisional).selection
    );
}

#[test]
fn pinned_forces_inherited_on_third_party_catalog() {
    // Duckets' live shape: local catalog, no xAI families. The upstream
    // inheritance gate can never engage here; the pin must close it.
    let third_party = snapshot(&[Some("lm-studio"), Some("maya")]);
    assert_eq!(
        resolve_presentation(false, true, third_party.clone()).selection,
        TaskModelSelection::Inherited
    );
    assert_eq!(
        resolve_presentation(true, true, third_party).selection,
        TaskModelSelection::Inherited
    );
}

#[test]
fn unpinned_third_party_catalog_stays_selectable() {
    let third_party = snapshot(&[Some("lm-studio"), Some("maya")]);
    assert_eq!(
        resolve_presentation(true, false, third_party).selection,
        TaskModelSelection::Selectable
    );
}
