//! Work that keeps the processor or the disk busy, away from the threads that answer the user.

use takeworks_programs::Stop;

use crate::Result;

/// Runs `work` on a thread that may wait. Dropping the future calls it off.
pub(crate) async fn busy<T: Send + 'static>(work: impl FnOnce(&Stop) -> Result<T> + Send + 'static) -> Result<T> {
    struct StopWhenDropped(Stop);
    impl Drop for StopWhenDropped {
        fn drop(&mut self) {
            self.0.stop();
        }
    }
    let stop = Stop::default();
    let _guard = StopWhenDropped(stop.clone());
    tokio::task::spawn_blocking(move || work(&stop)).await.map_err(std::io::Error::other)?
}
