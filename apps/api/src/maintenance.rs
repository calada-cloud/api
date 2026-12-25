use std::time::Duration;

use calada_core::{CaladaUseCase, domain::platform::history::Schedule};
use jiff::Timestamp;
use tokio::time::{MissedTickBehavior, interval};

const PERIOD: Duration = Duration::from_secs(30);

pub async fn run(usecase: CaladaUseCase) {
    let mut ticks = interval(PERIOD);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut memory = Schedule::starting(Timestamp::now());
    loop {
        ticks.tick().await;
        if let Err(error) = usecase.settle_abandoned_creations().await {
            tracing::warn!(%error, "interrupted creations are not settled yet");
        }
        if let Err(error) = usecase.record_memory(&mut memory, Timestamp::now()).await {
            tracing::warn!(%error, "the memory of today is not recorded yet");
        }
        match usecase.erase_expired_audit_entries().await {
            Ok(0) => {}
            Ok(erased) => tracing::info!(erased, "audit entries older than one year erased"),
            Err(error) => tracing::warn!(%error, "old audit entries are not erased yet"),
        }
    }
}
