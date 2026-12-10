//! The row a handler writes for each fire, and the reads that find those rows.

use chrono::{DateTime, Utc};
use fundamental_db::{Filter, QueryBuilder, QueryExecutor};
use fundamental_macros::Model;
use fundamental_sql::SqlPool;
use uuid::Uuid;

/// One committed effect of one fire.
#[derive(Clone, Debug, Model)]
#[model(sql)]
pub struct Effect {
    #[model(id)]
    pub id: Uuid,
    pub kind: String,
    pub subject: String,
    pub due_at: DateTime<Utc>,
    pub fired_at: DateTime<Utc>,
    pub sequence: i64,
}

/// Every committed effect, in the order the handler wrote them.
pub async fn effects(pool: &SqlPool) -> Vec<Effect> {
    let mut effects = pool
        .query_executor::<Effect>()
        .execute(&QueryBuilder::new().already_addressed())
        .await
        .expect("read the effects");
    effects.sort_by_key(|effect| effect.sequence);
    effects
}

/// How many committed effects there are about `subject`.
pub async fn effects_for(pool: &SqlPool, subject: &str) -> usize {
    pool.query_executor::<Effect>()
        .execute(
            &QueryBuilder::new()
                .filter(Filter::eq(Effect::SUBJECT, subject))
                .already_addressed(),
        )
        .await
        .expect("read the effects")
        .len()
}
