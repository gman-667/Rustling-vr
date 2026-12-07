//! `CrawlTracker`: getting down low in the room crawls (the swimming pose), when the server
//! allows it.

use crate::settings::VRSettings;

/// What `CrawlTracker` reads of the game and does to it.
pub trait CrawlWorld {
    /// `NetworkHelper.serverAllowsCrawling`.
    fn server_allows_crawling(&self) -> bool;
    fn is_alive(&self) -> bool;
    fn is_spectator(&self) -> bool;
    fn is_sleeping(&self) -> bool;
    fn is_passenger(&self) -> bool;
    /// `player.getPose() == Pose.SWIMMING`.
    fn pose_is_swimming(&self) -> bool;
    /// `player.setPose(Pose.SWIMMING)`.
    fn set_pose_swimming(&mut self);
    /// Sends the `CRAWL` Vivecraft packet, `[crawling as byte]` (if connected).
    fn send_crawl_packet(&mut self, crawling: bool);
    /// `mc.vr.hmdPivotHistory.averagePosition(seconds)`'s y, in the room.
    fn hmd_pivot_average_y(&self, seconds: f64) -> f64;
    /// `vrPlayer.worldScale`.
    fn world_scale(&self) -> f32;
}

/// `CrawlTracker`.
#[derive(Clone, Debug, Default)]
pub struct CrawlTracker {
    was_crawling: bool,
    pub crawling: bool,
    pub crawlsteresis: bool,
}

impl CrawlTracker {
    /// `isActive(player)`.
    pub fn is_active(&self, w: &impl CrawlWorld, settings: &VRSettings) -> bool {
        if settings.seated {
            false
        } else if !settings.allow_crawling {
            false
        } else if !w.server_allows_crawling() {
            false
        } else if !w.is_alive() {
            false
        } else if w.is_spectator() {
            false
        } else if w.is_sleeping() {
            false
        } else {
            !w.is_passenger()
        }
    }

    /// `reset(player)`.
    pub fn reset(&mut self, w: &mut impl CrawlWorld) {
        self.crawling = false;
        self.crawlsteresis = false;
        self.update_state(w);
    }

    /// `doProcess(player)`.
    pub fn do_process(&mut self, w: &mut impl CrawlWorld, settings: &VRSettings) {
        self.crawling = w.hmd_pivot_average_y(f64::from(0.2f32)) * f64::from(w.world_scale()) + f64::from(0.1f32)
            < f64::from(settings.crawl_threshold);
        self.update_state(w);
    }

    /// `updateState(player)`.
    fn update_state(&mut self, w: &mut impl CrawlWorld) {
        if self.crawling != self.was_crawling {
            if self.crawling {
                w.set_pose_swimming();
                self.crawlsteresis = true;
            }
            if w.server_allows_crawling() {
                w.send_crawl_packet(self.crawling);
            }
            self.was_crawling = self.crawling;
        }
        if !self.crawling && !w.pose_is_swimming() {
            self.crawlsteresis = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Room {
        head_y: f64,
        swimming: bool,
        sent: Vec<bool>,
    }
    impl CrawlWorld for Room {
        fn server_allows_crawling(&self) -> bool { true }
        fn is_alive(&self) -> bool { true }
        fn is_spectator(&self) -> bool { false }
        fn is_sleeping(&self) -> bool { false }
        fn is_passenger(&self) -> bool { false }
        fn pose_is_swimming(&self) -> bool { self.swimming }
        fn set_pose_swimming(&mut self) { self.swimming = true; }
        fn send_crawl_packet(&mut self, crawling: bool) { self.sent.push(crawling); }
        fn hmd_pivot_average_y(&self, _: f64) -> f64 { self.head_y }
        fn world_scale(&self) -> f32 { 1.0 }
    }

    #[test]
    fn crawls_below_threshold_and_tells_the_server_once() {
        let settings = VRSettings::default();
        let mut w = Room { head_y: 0.5, swimming: false, sent: Vec::new() };
        let mut t = CrawlTracker::default();
        t.do_process(&mut w, &settings);
        t.do_process(&mut w, &settings);
        assert!(t.crawling && t.crawlsteresis && w.swimming);
        assert_eq!(w.sent, [true]);
        w.head_y = 1.5;
        t.do_process(&mut w, &settings);
        assert!(!t.crawling);
        // Still in the swimming pose: the hysteresis holds.
        assert!(t.crawlsteresis);
        assert_eq!(w.sent, [true, false]);
    }
}
