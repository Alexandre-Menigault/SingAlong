//! Mise à jour incrémentale des modèles Slint.

use slint::Model;
use slint::VecModel;

/// Met à jour un modèle sans recréer les lignes inchangées : seules les lignes réellement
/// ajoutées/retirées sont recréées, les autres sont modifiées sur place. Indispensable pour
/// qu'un double-clic reste détecté quand le premier clic rafraîchit la liste.
pub(super) fn sync_model<T: Clone + PartialEq + 'static>(
    model: &VecModel<T>,
    new: Vec<T>,
    same: impl Fn(&T, &T) -> bool,
) {
    let old: Vec<T> = model.iter().collect();
    let mut pre = 0;
    while pre < old.len() && pre < new.len() && same(&old[pre], &new[pre]) {
        pre += 1;
    }
    let mut suf = 0;
    while pre + suf < old.len() && pre + suf < new.len() && same(&old[old.len() - 1 - suf], &new[new.len() - 1 - suf]) {
        suf += 1;
    }
    for _ in 0..(old.len() - pre - suf) {
        model.remove(pre);
    }
    for (k, item) in new[pre..new.len() - suf].iter().enumerate() {
        model.insert(pre + k, item.clone());
    }
    for i in 0..pre {
        if old[i] != new[i] {
            model.set_row_data(i, new[i].clone());
        }
    }
    for j in 0..suf {
        let (o, n) = (old.len() - suf + j, new.len() - suf + j);
        if old[o] != new[n] {
            model.set_row_data(n, new[n].clone());
        }
    }
}
