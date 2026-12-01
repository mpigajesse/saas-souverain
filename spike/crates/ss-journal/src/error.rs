use thiserror::Error;

#[derive(Debug, Error)]
pub enum JournalError {
    #[error("IO : {0}")]
    Io(#[from] std::io::Error),
    #[error("déchiffrement : {0}")]
    Crypto(#[from] ss_crypto::CryptoError),
    #[error("désérialisation CBOR")]
    Cbor,
    #[error("journal corrompu à l'index {index}")]
    Corrupted { index: u64 },
    /// Dernière trame incomplète : résultat normal d'un arrêt brutal pendant
    /// une écriture. Les `octets_valides` premiers octets forment des trames
    /// complètes ; `Journal::reparer` coupe le reste (C-05).
    #[error("trame {index} tronquée en fin de journal ({octets_valides} octets valides)")]
    TrameTronquee { index: u64, octets_valides: u64 },
    /// Une entrée ne peut pas porter une époque inférieure à la précédente :
    /// un ancien primaire ne réécrit pas l'histoire (C-06).
    #[error("régression d'époque : dernière {derniere}, reçue {recue}")]
    EpochRegression { derniere: u64, recue: u64 },
}
