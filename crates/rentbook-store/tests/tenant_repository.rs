use rentbook_core::leasing::application::{TenantRepository, TenantRepositoryError};
use rentbook_core::leasing::domain::{Tenant, TenantDetails};
use rentbook_core::shared::{Currency, TenantId};
use rentbook_store::{migrations, SqliteTenantRepository};
use rentbook_vault::{begin_setup, confirm_setup_with, Argon2Params, UnlockedVault};
use tempfile::TempDir;

fn open_vault() -> (TempDir, UnlockedVault) {
    let dir = TempDir::new().unwrap();
    let pending = begin_setup(
        dir.path(),
        Currency::new("ILS").unwrap(),
        "correct horse battery staple",
        Argon2Params::insecure_for_tests(),
    )
    .unwrap();
    let words = pending.recovery_words().join(" ");
    let vault = confirm_setup_with(&pending, &words, migrations()).unwrap();
    (dir, vault)
}

fn tenant(id: u64, details: TenantDetails) -> Tenant {
    Tenant::new(TenantId::from_raw(id), details).unwrap()
}

fn named(name: &str) -> TenantDetails {
    TenantDetails {
        display_name: name.into(),
        ..TenantDetails::default()
    }
}

fn complete() -> TenantDetails {
    TenantDetails {
        display_name: "Dana Levi".into(),
        phone: Some("+972-50-000-0000".into()),
        email: Some("dana@example.invalid".into()),
        notes: Some("Prefers bank transfer".into()),
    }
}

#[test]
fn tenants_with_and_without_optional_details_read_back_equal() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteTenantRepository::new(vault.connection());
    let sparse = tenant(1, named("Yossi"));
    let full = tenant(2, complete());

    repo.insert(sparse.clone()).unwrap();
    repo.insert(full.clone()).unwrap();

    let reloaded = repo.get(TenantId::from_raw(1)).unwrap().unwrap();
    assert_eq!(reloaded, sparse);
    assert_eq!(reloaded.email(), None);
    assert_eq!(repo.get(TenantId::from_raw(2)), Ok(Some(full.clone())));
    assert_eq!(repo.all(), Ok(vec![sparse, full]));
    assert_eq!(repo.get(TenantId::from_raw(3)), Ok(None));
}

#[test]
fn saving_an_edited_tenant_replaces_every_detail() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteTenantRepository::new(vault.connection());
    repo.insert(tenant(1, complete())).unwrap();

    let mut edited = repo.get(TenantId::from_raw(1)).unwrap().unwrap();
    edited.edit(named("Dana Cohen")).unwrap();
    repo.save(edited.clone()).unwrap();

    assert_eq!(repo.get(TenantId::from_raw(1)), Ok(Some(edited)));
}

#[test]
fn inserting_an_existing_tenant_id_is_already_exists_and_saving_an_unknown_one_is_not_found() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteTenantRepository::new(vault.connection());
    repo.insert(tenant(1, named("Dana"))).unwrap();

    assert_eq!(
        repo.insert(tenant(1, named("Other"))),
        Err(TenantRepositoryError::AlreadyExists(TenantId::from_raw(1)))
    );
    assert_eq!(
        repo.save(tenant(2, named("Noa"))),
        Err(TenantRepositoryError::NotFound(TenantId::from_raw(2)))
    );
    assert_eq!(
        repo.get(TenantId::from_raw(1)),
        Ok(Some(tenant(1, named("Dana"))))
    );
}

#[test]
fn next_id_follows_the_highest_stored_tenant() {
    let (_dir, vault) = open_vault();
    let mut repo = SqliteTenantRepository::new(vault.connection());
    assert_eq!(repo.next_id(), Ok(TenantId::from_raw(1)));

    repo.insert(tenant(7, named("Dana"))).unwrap();
    repo.insert(tenant(3, named("Noa"))).unwrap();

    assert_eq!(repo.next_id(), Ok(TenantId::from_raw(8)));
}

#[test]
fn a_stored_tenant_without_a_name_is_a_storage_error() {
    let (_dir, vault) = open_vault();
    vault
        .connection()
        .execute(
            "INSERT INTO leasing_tenant (id, display_name) VALUES (1, '  ')",
            [],
        )
        .unwrap();

    let repo = SqliteTenantRepository::new(vault.connection());
    assert!(matches!(
        repo.get(TenantId::from_raw(1)),
        Err(TenantRepositoryError::Storage(_))
    ));
}
