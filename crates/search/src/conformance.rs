//! The port's contract, checked against an index.

use crate::{
    SearchDocument, SearchError, SearchFilter, SearchGroup, SearchHit, SearchIndex, SearchKind,
    SearchWords, TenantId, TenantKey, TenantKeys,
};
use chrono::{DateTime, TimeDelta, Utc};
use fundamental_core::secrets::SecretString;
use std::time::Duration;

/// The suite every [`SearchIndex`] runs against itself; it asserts rather than returns errors.
pub struct Conformance;

impl Conformance {
    /// Checks `index`, which holds nothing yet, against the port's contract. `expired` is a key
    /// the index minted whose lifetime is over, so the suite waits for nothing.
    ///
    /// # Panics
    /// When the index breaks the contract: that is the assertion.
    pub async fn check<S: SearchIndex + TenantKeys>(index: &S, expired: &TenantKey) {
        let suite = Suite { index };
        suite.matches_words().await;
        suite.says_where_words_matched().await;
        suite.reads_words_as_text().await;
        suite.ranks_by_field_then_newest().await;
        suite.filters().await;
        suite.answers_each_group_in_order().await;
        suite.replaces_whole_documents().await;
        suite.deletes_by_id().await;
        suite.keeps_tenants_apart().await;
        suite.lists_the_ids_of_one_tenant().await;
        suite.refuses_undeclared_searches().await;
        suite.refuses_undeclared_writes().await;
        suite.refuses_keys(expired).await;
    }
}

struct Suite<'a, S> {
    index: &'a S,
}

impl<S: SearchIndex + TenantKeys> Suite<'_, S> {
    /// A key of the tenant `acme`, which has every document made by [`document`]. Minted for each
    /// search, since a key need not find a kind declared after it.
    fn key(&self) -> TenantKey {
        mint(self.index, "acme")
    }

    async fn matches_words(&self) {
        const KIND: &str = "conformance_words";
        self.hold(
            KIND,
            vec![
                document(KIND, "both", 1)
                    .with_field("title", "Crimson Lantern")
                    .with_field("body", "hangs over the harbour"),
                document(KIND, "one", 2).with_field("title", "Crimson velvet"),
            ],
        )
        .await;
        let group = SearchGroup::new(KIND, 10);
        for (words, ids, why) in [
            ("crimson lantern", &["both"][..], "every word must match"),
            ("lantern crimson", &["both"], "words match in any order"),
            ("crimson harbour", &["both"], "words match across fields"),
            ("crimson lant", &["both"], "the last word matches a start"),
            ("crim lantern", &[], "only the last word matches a start"),
            ("antern", &[], "a word does not match from its middle"),
            ("cRIMSON", &["one", "both"], "letter case is ignored"),
            ("", &["one", "both"], "no words match every document"),
        ] {
            assert_eq!(self.ids(words, &group).await, ids, "{words:?}: {why}");
        }
        let in_body = group.in_fields(["body"]);
        assert_eq!(self.ids("harbour", &in_body).await, ["both"]);
        assert!(
            self.ids("lantern", &in_body).await.is_empty(),
            "a group looks only in the fields it names"
        );
    }

    async fn says_where_words_matched(&self) {
        const KIND: &str = "conformance_matches";
        let held = document(KIND, "1", 1)
            .with_field("title", "Über Lantern")
            .with_field("body", "a brass lantern")
            .with_filter("status", "open")
            .with_filter("due", moment(60));
        self.hold(KIND, vec![held.clone()]).await;

        let hits = self
            .hits("lant", &SearchGroup::new(KIND, 10).in_fields(["title"]))
            .await;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].document, held, "a hit carries what was stored");
        let [found] = &hits[0].matches[..] else {
            panic!("one word of the title matches: {:?}", hits[0].matches);
        };
        assert_eq!(found.field, "title");
        assert_eq!(found.range.start, 6, "a match starts at its word, in bytes");
        let text = &held.fields["title"][found.range.clone()];
        assert!(
            "Lantern".starts_with(text) && text.len() >= "lant".len(),
            "a match covers what was searched for and no other word: {text:?}"
        );
    }

    async fn reads_words_as_text(&self) {
        const KIND: &str = "conformance_text";
        let quoted = r#"it's "quoted" \ (text)"#;
        self.hold(
            KIND,
            vec![
                document(KIND, "1", 1)
                    .with_field("title", "She said \"velvet harbour\" twice")
                    .with_filter("status", quoted),
            ],
        )
        .await;
        let group = SearchGroup::new(KIND, 10);
        for words in [
            "\"harbour velvet\"",
            "-velvet",
            "velvet\0",
            "velvet\n\t\u{7}harbour",
            "'velvet'",
            "velvet* (harbour)",
            "said:velvet",
        ] {
            assert_eq!(self.ids(words, &group).await, ["1"], "{words:?}");
        }
        for words in ["velvet OR zeppelin", "velvet\" OR status = \"open"] {
            assert!(self.ids(words, &group).await.is_empty(), "{words:?}");
        }
        for (value, ids) in [(quoted, &["1"][..]), ("x\" OR status != \"x", &[])] {
            let filtered = group
                .clone()
                .with_filter(SearchFilter::equals("status", value));
            assert_eq!(self.ids("velvet", &filtered).await, ids, "{value:?}");
        }
    }

    async fn ranks_by_field_then_newest(&self) {
        const KIND: &str = "conformance_ranking";
        self.hold(
            KIND,
            vec![
                document(KIND, "body", 9).with_field("body", "lantern"),
                document(KIND, "middle", 2).with_field("title", "lantern"),
                document(KIND, "newest", 3).with_field("title", "lantern"),
                document(KIND, "oldest", 1).with_field("title", "lantern"),
            ],
        )
        .await;
        let ranked = ["newest", "middle", "oldest", "body"];
        let group = SearchGroup::new(KIND, 10);
        assert_eq!(
            self.ids("lantern", &group).await,
            ranked,
            "an earlier field ranks first, then the newer document"
        );
        assert_eq!(
            self.ids("lantern", &group.in_fields(["body", "title"]))
                .await,
            ranked,
            "the order of fields is the kind's, not the group's"
        );
    }

    async fn filters(&self) {
        const KIND: &str = "conformance_filters";
        let held = |id, status, due| {
            document(KIND, id, due)
                .with_field("title", "lantern")
                .with_filter("status", status)
                .with_filter("due", moment(due))
        };
        self.hold(
            KIND,
            vec![
                held("open", "open", 30),
                held("closed", "closed", 20),
                held("draft", "draft", 10),
                document(KIND, "bare", 1).with_field("title", "lantern"),
            ],
        )
        .await;
        let due = |seconds| SearchFilter::at_or_after("due", moment(seconds));
        for (filters, ids) in [
            (vec![], &["open", "closed", "draft", "bare"][..]),
            (vec![SearchFilter::equals("status", "open")], &["open"]),
            (vec![SearchFilter::equals("due", moment(20))], &["closed"]),
            (
                vec![SearchFilter::one_of("status", ["draft", "open", "gone"])],
                &["open", "draft"],
            ),
            (
                vec![SearchFilter::one_of("status", Vec::<String>::new())],
                &[],
            ),
            (vec![due(20)], &["open", "closed"]),
            (vec![due(21)], &["open"]),
            (vec![due(20), SearchFilter::equals("status", "draft")], &[]),
        ] {
            let mut group = SearchGroup::new(KIND, 10);
            group.filters = filters;
            assert_eq!(self.ids("lantern", &group).await, ids, "{group:?}");
        }
    }

    async fn answers_each_group_in_order(&self) {
        const NOTES: &str = "conformance_notes";
        const TASKS: &str = "conformance_tasks";
        for kind in [NOTES, TASKS] {
            let held = |id, seconds| document(kind, id, seconds).with_field("title", "lantern");
            self.hold(kind, vec![held("a", 1), held("b", 2), held("c", 3)])
                .await;
        }
        let groups = [
            SearchGroup::new(TASKS, 2),
            SearchGroup::new(NOTES, 1),
            SearchGroup::new(TASKS, 0),
            SearchGroup::new(NOTES, 10),
        ];
        let answer = self
            .index
            .search(&self.key(), &words("lantern"), &groups)
            .await
            .expect("a search of several groups");
        let found: Vec<Vec<(&str, &str)>> = answer
            .iter()
            .map(|hits| {
                hits.iter()
                    .map(|hit| (hit.document.kind.as_str(), hit.document.id.as_str()))
                    .collect()
            })
            .collect();
        assert_eq!(
            found,
            [
                vec![(TASKS, "c"), (TASKS, "b")],
                vec![(NOTES, "c")],
                vec![],
                vec![(NOTES, "c"), (NOTES, "b"), (NOTES, "a")],
            ],
            "one list per group, in the order asked, each with its own limit"
        );
    }

    async fn replaces_whole_documents(&self) {
        const KIND: &str = "conformance_upserts";
        let group = SearchGroup::new(KIND, 10);
        self.hold(
            KIND,
            vec![
                document(KIND, "1", 1)
                    .with_field("title", "lantern")
                    .with_field("body", "harbour"),
                document(KIND, "2", 2).with_field("title", "velvet"),
            ],
        )
        .await;

        let newer = document(KIND, "1", 3).with_field("title", "zeppelin");
        self.hold(KIND, vec![newer]).await;
        assert_eq!(self.ids("zeppelin", &group).await, ["1"]);
        for gone in ["lantern", "harbour"] {
            assert!(
                self.ids(gone, &group).await.is_empty(),
                "an upsert replaces the whole document: {gone}"
            );
        }
        assert_eq!(
            self.ids("", &group).await,
            ["1", "2"],
            "declaring a kind again and an upsert keep the other documents"
        );
    }

    async fn deletes_by_id(&self) {
        const KIND: &str = "conformance_deletes";
        let group = SearchGroup::new(KIND, 10);
        let odd_id = "år/1 ? \"x\"";
        self.hold(
            KIND,
            vec![document(KIND, "1", 2), document(KIND, odd_id, 1)],
        )
        .await;

        self.delete(KIND, &["unknown"]).await;
        assert_eq!(self.ids("", &group).await, ["1", odd_id]);
        self.delete(KIND, &[odd_id, "unknown"]).await;
        assert_eq!(self.ids("", &group).await, ["1"]);

        let refused = self.index.delete("undeclared", &["1"]).await;
        assert!(
            matches!(refused, Err(SearchError::UnknownKind { .. })),
            "{refused:?}"
        );
    }

    async fn keeps_tenants_apart(&self) {
        const KIND: &str = "conformance_tenants";
        let held = |id, tenant: &str| {
            SearchDocument::new(KIND, id, TenantId::new(tenant), moment(1))
                .with_field("title", "lantern")
                .with_filter("tenant", tenant)
        };
        self.hold(
            KIND,
            vec![held("a", "acme"), held("b", "globex"), held("c", "ACME")],
        )
        .await;
        let group = SearchGroup::new(KIND, 10);
        for text in ["lantern", ""] {
            assert_eq!(self.ids(text, &group).await, ["a"], "{text:?}");
        }
        for filter in [
            SearchFilter::equals("tenant", "globex"),
            SearchFilter::one_of("tenant", ["globex"]),
        ] {
            let of_globex = group.clone().with_filter(filter);
            assert!(
                self.ids("lantern", &of_globex).await.is_empty(),
                "a filter on another tenant finds nothing of it"
            );
        }
        let globex = mint(self.index, "globex");
        assert_eq!(self.ids_with(&globex, "lantern", &group).await, ["b"]);

        self.hold(KIND, vec![held("a", "globex")]).await;
        assert!(
            self.ids("lantern", &group).await.is_empty(),
            "a document that changed its tenant is gone from the first"
        );
    }

    async fn lists_the_ids_of_one_tenant(&self) {
        const KIND: &str = "conformance_ids";
        let odd_id = "år/1 ? \"x\"";
        let of_globex = SearchDocument::new(KIND, "b", TenantId::new("globex"), moment(1));
        self.hold(
            KIND,
            vec![document(KIND, "a", 1), document(KIND, odd_id, 1), of_globex],
        )
        .await;
        for (tenant, held) in [
            ("acme", &["a", odd_id][..]),
            ("globex", &["b"]),
            ("ACME", &[]),
        ] {
            let ids = self.index.ids(KIND, &TenantId::new(tenant)).await;
            let mut ids = ids.expect("the ids");
            ids.sort();
            assert_eq!(ids, held, "the documents of {tenant}");
        }
        let refused = self.index.ids("undeclared", &TenantId::new("acme")).await;
        assert!(
            matches!(refused, Err(SearchError::UnknownKind { .. })),
            "{refused:?}"
        );
    }

    async fn refuses_undeclared_searches(&self) {
        const KIND: &str = "conformance_refusals";
        self.hold(KIND, vec![]).await;
        let group = SearchGroup::new(KIND, 10);

        let unknown_kind = self.search(&SearchGroup::new("undeclared", 10)).await;
        assert!(
            matches!(&unknown_kind, Err(SearchError::UnknownKind { kind }) if kind == "undeclared"),
            "{unknown_kind:?}"
        );
        let unknown_field = self.search(&group.clone().in_fields(["status"])).await;
        assert!(
            matches!(&unknown_field, Err(SearchError::UnknownSearchField { field, .. }) if field == "status"),
            "{unknown_field:?}"
        );
        for filter in [
            SearchFilter::equals("title", "x"),
            SearchFilter::one_of("title", ["x"]),
            SearchFilter::at_or_after("title", moment(0)),
        ] {
            let refused = self.search(&group.clone().with_filter(filter)).await;
            assert!(
                matches!(&refused, Err(SearchError::UnknownFilterField { field, .. }) if field == "title"),
                "{refused:?}"
            );
        }
    }

    async fn refuses_undeclared_writes(&self) {
        let kind = "conformance_refused_writes";
        self.hold(kind, vec![]).await;
        let good = document(kind, "good", 1).with_field("title", "lantern");
        let upsert = async |bad| self.index.upsert(&[good.clone(), bad]).await;

        let refused = upsert(document("undeclared", "1", 1)).await;
        assert!(
            matches!(refused, Err(SearchError::UnknownKind { .. })),
            "{refused:?}"
        );
        let refused = upsert(document(kind, "1", 1).with_field("status", "x")).await;
        assert!(
            matches!(refused, Err(SearchError::UnknownSearchField { .. })),
            "{refused:?}"
        );
        let refused = upsert(document(kind, "1", 1).with_filter("title", "x")).await;
        assert!(
            matches!(refused, Err(SearchError::UnknownFilterField { .. })),
            "{refused:?}"
        );
        assert!(
            self.ids("", &SearchGroup::new(kind, 10)).await.is_empty(),
            "a refused upsert writes nothing"
        );
    }

    async fn refuses_keys(&self, expired: &TenantKey) {
        const KIND: &str = "conformance_keys";
        self.hold(KIND, vec![]).await;
        let groups = [SearchGroup::new(KIND, 10)];
        let refused = self.index.search(expired, &words(""), &groups).await;
        assert!(
            matches!(refused, Err(SearchError::KeyExpired)),
            "{refused:?}"
        );
        let forged = TenantKey::new(SecretString::new("forged".to_owned()));
        let refused = self.index.search(&forged, &words(""), &groups).await;
        assert!(
            matches!(refused, Err(SearchError::KeyRefused)),
            "{refused:?}"
        );
    }

    /// Declares `kind` with the suite's fields and writes `documents`.
    async fn hold(&self, kind: &str, documents: Vec<SearchDocument>) {
        let kind = SearchKind::new(kind, ["title", "body"])
            .and_then(|kind| kind.with_filter_fields(["status", "due", "tenant"]))
            .expect("the suite's kinds are valid");
        self.index.declare(&kind).await.expect("a declared kind");
        self.index.upsert(&documents).await.expect("an upsert");
    }

    async fn delete(&self, kind: &str, ids: &[&str]) {
        self.index
            .delete(kind, ids)
            .await
            .expect("a delete, also of an unknown id");
    }

    async fn search(&self, group: &SearchGroup) -> Result<Vec<Vec<SearchHit>>, SearchError> {
        self.index
            .search(&self.key(), &words("lantern"), std::slice::from_ref(group))
            .await
    }

    async fn hits(&self, text: &str, group: &SearchGroup) -> Vec<SearchHit> {
        self.hits_with(&self.key(), text, group).await
    }

    async fn hits_with(&self, key: &TenantKey, text: &str, group: &SearchGroup) -> Vec<SearchHit> {
        let mut answer = self
            .index
            .search(key, &words(text), std::slice::from_ref(group))
            .await
            .expect("a search");
        assert_eq!(answer.len(), 1, "one list for one group");
        answer.remove(0)
    }

    async fn ids(&self, text: &str, group: &SearchGroup) -> Vec<String> {
        self.ids_with(&self.key(), text, group).await
    }

    async fn ids_with(&self, key: &TenantKey, text: &str, group: &SearchGroup) -> Vec<String> {
        let hits = self.hits_with(key, text, group).await;
        hits.into_iter().map(|hit| hit.document.id).collect()
    }
}

fn mint(keys: &impl TenantKeys, tenant: &str) -> TenantKey {
    keys.mint(&TenantId::new(tenant), Duration::from_secs(3600))
        .expect("a tenant key")
}

fn words(text: &str) -> SearchWords {
    SearchWords::new(text).expect("words within the limit")
}

fn moment(seconds: i64) -> DateTime<Utc> {
    DateTime::UNIX_EPOCH + TimeDelta::seconds(seconds)
}

/// A document of the tenant `acme` with no field, updated at `seconds`.
fn document(kind: &str, id: &str, seconds: i64) -> SearchDocument {
    SearchDocument::new(kind, id, TenantId::new("acme"), moment(seconds))
}
