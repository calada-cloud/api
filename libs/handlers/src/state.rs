use calada_auth::FerrisKeyVerifier;
use calada_core::CaladaUseCase;

#[derive(Clone)]
pub struct AppState {
    pub usecase: CaladaUseCase,
    pub verifier: FerrisKeyVerifier,
}
