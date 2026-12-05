//! Actions requested from the trainer menu: script/native features go
//! through [`knobs::game`], and teleports fall back to [`knobs::player`].

use crate::knobs::{self, NO_PLAYER};
use crate::model::{Id, Value};

/// The features that act on the game world. Single player only.
pub trait GameActions: Send {
    fn available(&self, id: Id) -> Result<(), String>;
    fn value(&self, id: Id) -> Value;
    fn apply(&mut self, id: Id, value: Value) -> Result<Option<String>, String>;
}

pub const NOT_YET: &str = "Not available: game actions hook is not active (LUCIAS_GAME_ACTIONS=1).";

pub struct NotYet;

/// For an item the game actions do not do (yet) while they run: the old answer,
/// [`NOT_YET`], told the player to turn on a hook that was on.
pub const NOT_DONE: &str = "Not available yet: this build has no way to do it in the game.";

/// [`NOT_YET`] while the game actions are off, else [`NOT_DONE`].
fn not_done() -> String {
    if knobs::game().is_some() { NOT_DONE.into() } else { NOT_YET.into() }
}

impl GameActions for NotYet {
    fn available(&self, _: Id) -> Result<(), String> {
        Err(NOT_YET.into())
    }
    fn value(&self, _: Id) -> Value {
        Value::None
    }
    fn apply(&mut self, _: Id, _: Value) -> Result<Option<String>, String> {
        Err(NOT_YET.into())
    }
}

const HOLD_MS: u32 = 3000;
const HOP_M: f32 = 10.0;

#[derive(Default)]
pub struct Player {
    saved: Option<[f32; 3]>,
}

fn hook() -> Result<&'static knobs::PlayerHook, String> {
    knobs::player().ok_or_else(|| NO_PLAYER.to_string())
}

fn at(p: [f32; 3]) -> String {
    format!("({:.1}, {:.1}, {:.1})", p[0], p[1], p[2])
}

impl GameActions for Player {
    fn available(&self, id: Id) -> Result<(), String> {
        if let Some(answer) = knobs::game().and_then(|game| (game.available)(id)) {
            return answer;
        }
        match id {
            "teleport.save" | "teleport.forward" => (hook()?.ready)(),
            "teleport.load" => {
                (hook()?.ready)()?;
                self.saved
                    .map(|_| ())
                    .ok_or_else(|| "Nothing saved yet: use Save position first.".into())
            }
            "teleport.vice" => {
                let hook = hook()?;
                (hook.ready)()?;
                (hook.place)("vice").map(|_| ()).ok_or_else(|| {
                    "No Vice City position: set LUCIAS_VICE_CITY=x,y,z.".into()
                })
            }
            _ => Err(not_done()),
        }
    }

    fn value(&self, id: Id) -> Value {
        knobs::game()
            .and_then(|game| (game.value)(id))
            .unwrap_or(Value::None)
    }

    fn apply(&mut self, id: Id, value: Value) -> Result<Option<String>, String> {
        self.available(id)?;
        if let Some(answer) = knobs::game().and_then(|game| (game.apply)(id, value)) {
            return answer;
        }
        let hook = hook()?;
        match id {
            "teleport.save" => {
                let here = (hook.position)()?;
                self.saved = Some(here);
                Ok(Some(format!("Saved {}.", at(here))))
            }
            "teleport.load" => {
                let to = self.saved.ok_or("Nothing saved yet.")?;
                (hook.teleport)(to, HOLD_MS).map(Some)
            }
            "teleport.forward" => {
                let here = (hook.position)()?;
                let [hx, hy] = (hook.heading)().ok_or("The player's heading is not known.")?;
                let to = [here[0] + hx * HOP_M, here[1] + hy * HOP_M, here[2]];
                (hook.teleport)(to, HOLD_MS / 3).map(Some)
            }
            "teleport.vice" => {
                let to = (hook.place)("vice").ok_or("No Vice City position.")?;
                (hook.teleport)(to, HOLD_MS * 2).map(Some)
            }
            _ => {
                let _ = value;
                Err(not_done())
            }
        }
    }
}
