use super::*;

// AGT-100 — the scope holds inside the work and a task it spawns, and nowhere else.
#[tokio::test]
async fn a_scope_holds_inside_its_work_and_what_it_spawns() {
    assert_eq!(scoped_profile(), None);
    let inner = within_profile("p-1".into(), async {
        let spawned = spawn_within_profile(async { scoped_profile() })
            .await
            .expect("spawned");
        (scoped_profile(), spawned)
    })
    .await;
    assert_eq!(inner, (Some("p-1".into()), Some("p-1".into())));
    assert_eq!(scoped_profile(), None);
}

// PFL-051C — work across the profiles keeps the profile it was scoped to, a task it spawns
// reaches them too, and work within one profile reaches no other again.
#[tokio::test]
async fn pfl_051c_work_across_the_profiles_keeps_its_own() {
    assert!(!reaches_every_profile());
    let (kept, every, spawned, narrowed) = within_profile("p-1".into(), async {
        across_profiles(async {
            let spawned = spawn_within_profile(async { reaches_every_profile() })
                .await
                .expect("spawned");
            let narrowed = within_profile("p-2".into(), async { reaches_every_profile() }).await;
            (scoped_profile(), reaches_every_profile(), spawned, narrowed)
        })
        .await
    })
    .await;
    assert_eq!(kept, Some("p-1".into()));
    assert!(every && spawned && !narrowed);
    assert!(!reaches_every_profile());
}
