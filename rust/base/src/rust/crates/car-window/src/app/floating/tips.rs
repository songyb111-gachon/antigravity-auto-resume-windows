//! SoftTipWindow and SoftLayerFade: a tip's card on a window of its own beside its owner, so the owner's edge never cuts
//! it. It takes no pointer, no keyboard and no focus, nothing is drawn round it, and a screen reader is told what it always
//! was: the words are its owner's own.
use super::*;
use car_ui::tip::{DELAY, Tip};
use std::time::Duration;

/// What a card is made on and drawn with.
#[derive(Clone, Copy)]
pub(super) struct On<'a> {
    pub owner: &'a Window,
    pub skin: &'a Skin,
    pub setter: &'a Typesetter,
    pub drawing: &'a Drawing,
    pub clock: &'a Clock,
    pub room: Room,
}
struct Card {
    of: NodeId,
    pane: Pane,
    alpha: u8,
}
#[derive(Default)]
pub(super) struct Tips {
    /// The caption button under the pointer, and its name.
    caption: Option<(NodeId, Tip)>,
    cards: Vec<Card>,
}
impl Tips {
    pub fn hide(&mut self) {
        self.caption = None;
        self.cards.clear()
    }
    /// ChromeHost.Hovered and ShowTip, for the window and every dialog: each caption button says when its name is due, and
    /// that it is no longer.
    pub fn captions(&mut self, on: On<'_>, tree: &Tree) -> Drawn<()> {
        // Windows 11 shows its snap layouts over the maximise button instead (Chrome.SnapLayouts).
        let due = due(tree, ui::edge::windows_11());
        if self.caption.as_ref().map(|c| c.0) != due.as_ref().map(|d| d.0)
            && let Some((id, _)) = self.caption.take()
        {
            self.cards.retain(|card| card.of != id)
        }
        if self.caption.is_none()
            && let Some((id, name)) = due
        {
            let mut tip = Tip::caption(name);
            tip.enter(on.clock, DELAY);
            self.caption = Some((id, tip));
        }
        let Some((id, mut tip)) = self.caption.take() else {
            return Ok(());
        };
        tip.tick(on.clock);
        self.lay(on, id, &tip)?;
        self.caption = Some((id, tip));
        Ok(())
    }
    /// The page's own: each as far in, or out, as its fade is. One whose owner is gone goes with it.
    fn page(&mut self, on: On<'_>, nodes: &crate::page::Nodes) -> Drawn<()> {
        let caption = self.caption.as_ref().map(|c| c.0);
        self.cards
            .retain(|card| caption == Some(card.of) || nodes.tips.contains_key(&card.of));
        for (&id, tip) in &nodes.tips {
            self.lay(on, id, tip)?
        }
        Ok(())
    }
    fn lay(&mut self, on: On<'_>, of: NodeId, tip: &Tip) -> Drawn<()> {
        let alpha = tip.alpha(on.clock);
        let known = self.cards.iter().position(|card| card.of == of);
        if !tip.is_open() && (alpha == 0 || known.is_none()) {
            if let Some(i) = known {
                self.cards.remove(i);
            }
            return Ok(());
        }
        if let Some(i) = known {
            let card = &mut self.cards[i];
            if card.alpha != alpha {
                card.alpha = alpha;
                card.pane.layer.lay((alpha, 0))?
            }
            return Ok(());
        }
        let pointer = desktop::pointer();
        let Some(work) = Screens::now().of(pointer).map(|m| m.work) else {
            return Ok(());
        };
        let scale = on.room.scale;
        let measure = crate::page::measure(on.setter, on.room);
        let at = tip.place(&measure, work, (pointer.x, pointer.y), on.room.flow);
        // Drawn once: the picture is the same at every step of its fade.
        let mut pane = Pane::made(on.owner, on.drawing, at, scale, Edges::default(), true)?;
        pane.layer.draw(|painter| {
            tip.paint(
                &Paint {
                    painter,
                    skin: on.skin,
                    setter: on.setter,
                    clock: on.clock,
                    flow: on.room.flow,
                    text: TextSize::default(),
                    ground: on.skin.colour(Token::Canvas),
                },
                Rect::new(0., 0., at.w as f32 / scale, at.h as f32 / scale),
            )
        })?;
        pane.layer.lay((alpha, 0))?;
        if on.owner.visible() {
            pane.layer.window.show(Show::Beside);
        }
        self.cards.push(Card { of, pane, alpha });
        Ok(())
    }
}
fn due(tree: &Tree, snaps: bool) -> Option<(NodeId, String)> {
    let mut due = None;
    tree.walk(|node| {
        if let Some(button) = tree.get::<CaptionButton>(node.id)
            && let Some((_, name)) = button.tip_at(snaps)
        {
            due = Some((node.id, name.to_owned()))
        }
    });
    due
}
impl Floating {
    /// The tips of the window's page, after `update` had its captions'. When to look again: a tip that is due, or up.
    pub fn tips(
        &mut self,
        owner: &Window,
        surface: &Surface<'_>,
        drawing: &Drawing,
        s: &mut Scene,
        visible: bool,
    ) -> Drawn<Option<Duration>> {
        let Scene { shell, clock, .. } = s;
        if !visible || owner.stance() == Stance::Minimised || !owner.enabled() {
            shell.nodes.leave(clock);
            self.tips.hide();
            return Ok(None);
        }
        shell.nodes.tips_turn(clock);
        let on = On {
            owner,
            skin: &surface.skin,
            setter: &surface.setter,
            drawing,
            clock,
            room: surface.room,
        };
        self.tips.page(on, &shell.nodes)?;
        let caption = self.tips.caption.as_ref().and_then(|c| c.1.deadline());
        let caption = caption.map(|at| at.saturating_sub(clock.now()));
        Ok([shell.nodes.deadline(clock), caption]
            .into_iter()
            .flatten()
            .min())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Nodes;
    use car_ui::{
        clock::{PRESS, TRANSITION},
        controls::{Control, Input, Where},
        layout::Style,
    };
    use ui::frame::{Button, Look};

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }
    /// A page of one line with a tip, and a caption of the three buttons.
    fn page() -> (Tree, Nodes, NodeId, [NodeId; 3]) {
        let mut tree = Tree::new(Style::default(), None);
        let root = tree.root();
        let line = tree.add(root, Style::default(), None).unwrap();
        let theme = measure::preferences().theme;
        let captions = COMMANDS.map(|b| {
            let name = format!("{b:?}");
            let button = CaptionButton::new(b, name, &theme);
            tree.add(root, Style::default(), Some(Box::new(button)))
                .unwrap()
        });
        let mut nodes = Nodes::default();
        let tip = Tip::new("The whole of the line", Duration::from_secs(5));
        nodes.tips.insert(line, tip);
        (tree, nodes, line, captions)
    }
    fn over(nodes: &mut Nodes, id: NodeId, clock: &Clock) {
        nodes.hover = Some((id, Point::new(1., 1.)));
        nodes.tips.get_mut(&id).unwrap().enter(clock, DELAY);
    }

    // SoftTip.Close, SoftTipWindow.Close, SoftLayerFade.Tick.
    #[test]
    fn a_tip_left_goes_on_fading_and_is_then_gone() {
        for (motion, half) in [(Motion::All, true), (Motion::Nothing, false)] {
            let clock = Clock::new(motion);
            let (_tree, mut nodes, line, _) = page();
            over(&mut nodes, line, &clock);
            assert_eq!(nodes.deadline(&clock), Some(DELAY));
            clock.tick(at(500));
            nodes.tips_turn(&clock);
            assert_eq!(nodes.deadline(&clock), Some(Duration::from_secs(5)));
            clock.tick(at(500) + TRANSITION);
            assert_eq!(nodes.tips[&line].alpha(&clock), 255);
            nodes.leave(&clock);
            assert!(nodes.hover.is_none() && !nodes.tips[&line].is_open());
            clock.tick(at(500) + TRANSITION + PRESS / 4);
            let alpha = nodes.tips[&line].alpha(&clock);
            assert_eq!((1..255).contains(&alpha), half, "{motion:?} {alpha}");
            clock.tick(at(500) + TRANSITION + PRESS);
            assert_eq!(nodes.tips[&line].alpha(&clock), 0);
            assert_eq!(nodes.deadline(&clock), None);
        }
    }

    // SoftChrome.cs:1213-1231.
    #[test]
    fn a_caption_button_says_its_name_and_the_maximise_button_leaves_it_to_the_snap_layouts() {
        let clock = Clock::new(Motion::All);
        let (mut tree, _, _, captions) = page();
        assert_eq!(due(&tree, true), None);
        for (id, command) in captions.into_iter().zip(COMMANDS) {
            tree.change::<CaptionButton>(id, |b| b.non_client(&clock, Look::Under));
            let name = Some((id, format!("{command:?}")));
            assert_eq!(due(&tree, false), name);
            assert_eq!(
                due(&tree, true),
                name.filter(|_| command != Button::Maximise)
            );
            tree.change::<CaptionButton>(id, |b| b.non_client(&clock, Look::Down));
            assert_eq!(due(&tree, false), None, "pressed");
            tree.change::<CaptionButton>(id, |b| b.non_client(&clock, Look::Rest));
        }
        // A dialog's own, which the pointer reaches as any other control.
        let place = Where {
            clock: &clock,
            rect: Rect::new(0., 0., 40., 30.),
            scale: 1.,
            flow: Flow::LeftToRight,
        };
        let close = captions[2];
        tree.change::<CaptionButton>(close, |b| {
            b.handle(place, Input::Move(Point::new(5., 5.))).change
        });
        assert_eq!(due(&tree, true).map(|d| d.0), Some(close));
    }

    #[test]
    #[ignore = "gui_lock.sh, layered windows of a hidden owner that are never shown"]
    fn a_tip_stands_in_a_window_of_its_own_that_takes_no_input_and_leaves_nothing() {
        let _aware = PerMonitor::enter();
        let mail = Rc::new(RefCell::new(Mail::default()));
        let theme = measure::preferences().theme;
        let owner = Window::unshown(
            Plan {
                kind: Kind::Main,
                title: TITLE,
                at: Pixels::new(-2400, 100, 1000, 618),
                sizes: Sizes::new((1000., 618.), (800., 420.)),
                framed: Some(chrome::framed(&theme)),
            },
            &mail,
        )
        .unwrap();
        let drawing = Drawing::new().unwrap();
        let surface = Surface {
            book: Book::default(),
            locale: "en",
            plug: &crate::plug::NoPlug,
            skin: Skin::new(&drawing, theme),
            egg_day: None,
            setter: Typesetter::new(&drawing, "en", Reading::LeftToRight),
            room: Room {
                width: 1000,
                height: 618,
                scale: 1.,
                flow: Flow::LeftToRight,
            },
            commands: Default::default(),
        };
        let clock = Clock::new(Motion::All);
        let on = On {
            owner: &owner,
            skin: &surface.skin,
            setter: &surface.setter,
            drawing: &drawing,
            clock: &clock,
            room: surface.room,
        };
        let (mut tree, mut nodes, line, captions) = page();
        let mut tips = Tips::default();
        over(&mut nodes, line, &clock);
        tips.page(on, &nodes).unwrap();
        assert!(tips.cards.is_empty());
        let mut now = at(500);
        clock.tick(now);
        nodes.tips_turn(&clock);
        tips.page(on, &nodes).unwrap();
        let [card] = &tips.cards[..] else { panic!() };
        assert!(card.alpha == 0 && !card.pane.layer.window.visible());
        assert_eq!(card.pane.at, card.pane.at.outside(card.pane.reach));
        now += TRANSITION;
        clock.tick(now);
        tips.page(on, &nodes).unwrap();
        assert_eq!(tips.cards[0].alpha, 255);
        nodes.leave(&clock);
        now += PRESS / 4;
        clock.tick(now);
        tips.page(on, &nodes).unwrap();
        assert!((1..255).contains(&tips.cards[0].alpha));
        now += PRESS;
        clock.tick(now);
        tips.page(on, &nodes).unwrap();
        assert!(tips.cards.is_empty());
        // A caption's name fades in, and is gone with the pointer.
        let close = captions[2];
        tree.change::<CaptionButton>(close, |b| b.non_client(&clock, Look::Under));
        tips.captions(on, &tree).unwrap();
        now += DELAY;
        clock.tick(now);
        tips.captions(on, &tree).unwrap();
        tips.page(on, &nodes).unwrap();
        assert_eq!(tips.cards.len(), 1);
        now += TRANSITION;
        clock.tick(now);
        tree.change::<CaptionButton>(close, |b| b.non_client(&clock, Look::Rest));
        tips.captions(on, &tree).unwrap();
        assert!(tips.cards.is_empty() && tips.caption.is_none());
    }
}
