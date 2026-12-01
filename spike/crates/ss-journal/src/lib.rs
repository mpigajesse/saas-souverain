mod entry;
mod error;
mod journal;

pub use entry::JournalEntry;
pub use error::JournalError;
pub use journal::Journal;

#[cfg(test)]
mod tests_c01 {
    use super::*;
    use ss_crypto::Dek;
    use std::io::Write;
    use tempfile::NamedTempFile;
    use uuid::Uuid;

    // C-05 : écrire un en-tête len=256 suivi de 40 octets (torn write),
    // puis len=0xFFFFFFFF (DoS). Attendu : une erreur à l'ouverture, jamais
    // d'entrée ignorée en silence ni d'allocation de 4 Gio. Réécrit le
    // 2026-12-01 : la version de la campagne affirmait le défaut.
    #[test]
    fn c05_journal_torn_write_et_en_tete_dos() {
        let dek = Dek::generate();

        // Cas 1 : torn write (len = 256, suivi de 40 octets seulement).
        let f1 = NamedTempFile::new().unwrap();
        ecrire(f1.path(), &[&256u32.to_le_bytes(), &[0x41u8; 40]]);
        let res = Journal::open(f1.path(), dek.clone());
        assert!(
            matches!(res, Err(JournalError::TrameTronquee { index: 0, octets_valides: 0 })),
            "torn write : attendu TrameTronquee, obtenu {:?}", res.as_ref().map(|j| j.len())
        );

        // Cas 2 : longueur hostile (0xFFFFFFFF) : Corrupted, sans allocation.
        let f2 = NamedTempFile::new().unwrap();
        ecrire(f2.path(), &[&0xFFFFFFFFu32.to_le_bytes(), &[0x42u8; 40]]);
        let res = Journal::open(f2.path(), dek.clone());
        assert!(
            matches!(res, Err(JournalError::Corrupted { index: 0 })),
            "len=0xFFFFFFFF : attendu Corrupted, obtenu {:?}", res.as_ref().map(|j| j.len())
        );

        // Cas 3 : en-tête lui-même tronqué (2 octets sur 4).
        let f3 = NamedTempFile::new().unwrap();
        ecrire(f3.path(), &[&[0x10u8, 0x00]]);
        assert!(matches!(Journal::open(f3.path(), dek), Err(JournalError::TrameTronquee { .. })));
    }

    // C-05 (suite) : une trame tronquée après des entrées valides se répare
    // explicitement ; les entrées complètes sont conservées.
    #[test]
    fn c05_reparation_d_une_fin_tronquee() {
        let dek = Dek::generate();
        let f = NamedTempFile::new().unwrap();
        let id = Uuid::new_v4();
        {
            let mut j = Journal::open(f.path(), dek.clone()).unwrap();
            j.append(1, id, "a", vec![1]).unwrap();
            j.append(1, id, "b", vec![2]).unwrap();
        }
        let taille_saine = std::fs::metadata(f.path()).unwrap().len();
        {
            let mut fichier = std::fs::OpenOptions::new().append(true).open(f.path()).unwrap();
            fichier.write_all(&300u32.to_le_bytes()).unwrap();
            fichier.write_all(&[0x7Fu8; 17]).unwrap();
        }
        assert!(matches!(
            Journal::open(f.path(), dek.clone()),
            Err(JournalError::TrameTronquee { index: 2, octets_valides }) if octets_valides == taille_saine
        ));
        assert_eq!(Journal::reparer(f.path()).unwrap(), Some(4 + 17));
        assert_eq!(std::fs::metadata(f.path()).unwrap().len(), taille_saine);
        let j = Journal::open(f.path(), dek.clone()).unwrap();
        assert_eq!(j.len(), 2);
        assert_eq!(j.read_all().unwrap().len(), 2);
        // Un journal sain n'est pas modifié.
        assert_eq!(Journal::reparer(f.path()).unwrap(), None);
        // Une longueur hostile n'est pas « réparée » : c'est une corruption.
        let f2 = NamedTempFile::new().unwrap();
        ecrire(f2.path(), &[&0xFFFFFFFFu32.to_le_bytes(), &[0u8; 8]]);
        assert!(matches!(Journal::reparer(f2.path()), Err(JournalError::Corrupted { index: 0 })));
    }

    // C-05 (suite) : une longueur hostile apparue après l'ouverture est
    // refusée par la lecture, sans allouer la taille annoncée.
    #[test]
    fn c05_lecture_refuse_une_longueur_hostile() {
        let dek = Dek::generate();
        let f = NamedTempFile::new().unwrap();
        let j = Journal::open(f.path(), dek).unwrap();
        ecrire(f.path(), &[&0xFFFFFFF0u32.to_le_bytes(), &[0u8; 8]]);
        assert!(matches!(j.read_all(), Err(JournalError::Corrupted { index: 0 })));
    }

    // C-06 : insérer une entrée epoch=4 après une entrée epoch=5.
    // Attendu : JournalError::EpochRegression (BLOQUE dans la campagne : la
    // variante n'existait pas).
    #[test]
    fn c06_regression_epoch_apres_epoch_superieur() {
        let f = NamedTempFile::new().unwrap();
        let dek = Dek::generate();
        let id = Uuid::new_v4();
        {
            let mut j = Journal::open(f.path(), dek.clone()).unwrap();
            assert_eq!(j.append(5, id, "epoch.5", vec![5]).unwrap(), 0);
            assert!(matches!(
                j.append(4, id, "epoch.4", vec![4]),
                Err(JournalError::EpochRegression { derniere: 5, recue: 4 })
            ));
            // Même époque et époque supérieure : acceptées.
            assert_eq!(j.append(5, id, "epoch.5b", vec![5]).unwrap(), 1);
            assert_eq!(j.append(6, id, "epoch.6", vec![6]).unwrap(), 2);
        }
        // Après réouverture, l'époque de la dernière entrée est retrouvée.
        let mut j = Journal::open(f.path(), dek).unwrap();
        assert!(matches!(
            j.append(5, id, "epoch.5c", vec![5]),
            Err(JournalError::EpochRegression { derniere: 6, recue: 5 })
        ));
        let toutes = j.read_all().unwrap();
        assert_eq!(toutes.iter().map(|e| e.epoch).collect::<Vec<_>>(), vec![5, 5, 6]);
    }

    fn ecrire(chemin: &std::path::Path, morceaux: &[&[u8]]) {
        let mut f = std::fs::File::create(chemin).unwrap();
        for m in morceaux {
            f.write_all(m).unwrap();
        }
        f.flush().unwrap();
    }
}
