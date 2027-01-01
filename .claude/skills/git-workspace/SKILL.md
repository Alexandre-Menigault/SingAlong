---
name: git-workspace
description: Règle git du projet SingAlong - toute modification se fait dans un workspace séparé (git worktree), jamais dans le checkout principal. À charger AVANT de créer, modifier, renommer ou supprimer un fichier du dépôt (code, docs, configuration, CI, packaging), même pour un changement d'une ligne, et avant tout commit.
---

# Un workspace séparé par modification

Chaque modification a son propre worktree et sa propre branche. Le checkout principal reste propre, sur `main`. La lecture et l'exploration du code n'ont pas besoin de worktree.

## Avant la première édition

1. Vérifie où tu es :

   ```bash
   git rev-parse --git-dir --git-common-dir
   git status --short --branch
   ```

   Si les deux chemins diffèrent, tu es déjà dans un worktree. Reste-y s'il correspond à la modification en cours, sinon crées-en un autre.

2. Crée le worktree à partir de `main`, avec une branche `<type>/<sujet-court>` (`feat`, `fix`, `docs`, `chore`, `refactor`) :

   ```bash
   git worktree add .claude/worktrees/<sujet-court> -b <type>/<sujet-court> main
   ```

3. Place la session dedans avec l'outil `EnterWorktree` (paramètre `path`). S'il n'est pas disponible, utilise des chemins absolus vers le worktree.

## Pendant la modification

- Toutes les éditions, builds, tests et commits se font dans le worktree.
- Une modification = un worktree. Une demande sans rapport prend un nouveau worktree ; une correction ou une suite de la même modification reste dans le même.
- Si le checkout principal contient des changements non commités, n'y touche pas (pas de `stash`, `checkout` ni `reset`) et signale-le si la modification en dépend.
- Messages de commit au format Conventional Commits (`feat: ...`, `fix: ...`).
- Avant de déclarer la modification terminée, si du code Rust ou la config Cargo a changé, lance les mêmes vérifications que la CI :

  ```bash
  cargo fmt --all --check
  cargo clippy --locked --workspace --all-targets -- -D warnings
  cargo test --locked --workspace
  ```

## À la fin

- Indique à l'utilisateur la branche et le chemin du worktree.
- Ne fusionne pas, ne pousse pas et ne supprime pas le worktree sans demande explicite.
- Après fusion, et sur demande, nettoie :

  ```bash
  git worktree remove .claude/worktrees/<sujet-court>
  git branch -d <type>/<sujet-court>
  ```
