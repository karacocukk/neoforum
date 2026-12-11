#[derive(Debug, Clone, Copy, Default)]
pub struct Actor {
    pub user_id: Option<i64>,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_forum_moderator: bool,
    pub is_banned: bool,
}

impl Actor {
    pub fn can_post(&self) -> bool {
        self.user_id.is_some() && !self.is_banned
    }

    pub fn can_moderate(&self) -> bool {
        !self.is_banned && (self.is_admin || self.is_moderator)
    }

    pub fn can_moderate_some_forum(&self) -> bool {
        !self.is_banned && (self.is_admin || self.is_moderator || self.is_forum_moderator)
    }

    pub fn can_admin(&self) -> bool {
        !self.is_banned && self.is_admin
    }

    /// Evaluates category/node visibility (`everyone`, `members`, `staff`, `admin`).
    pub fn can_view_access(&self, level: &str) -> bool {
        if self.is_banned {
            return level == "everyone";
        }
        match level {
            "admin" => self.is_admin,
            "staff" => self.is_admin || self.is_moderator,
            "members" => self.user_id.is_some(),
            _ => true,
        }
    }

    /// Evaluates category/node thread creation or reply permission (`members`, `staff`, `admin`, `locked`).
    pub fn can_write_access(&self, level: &str) -> bool {
        if !self.can_post() {
            return false;
        }
        match level {
            "locked" | "none" => false,
            "admin" => self.is_admin,
            "staff" => self.is_admin || self.is_moderator,
            _ => true,
        }
    }

    pub fn can_edit_post(&self, author_id: i64, thread_locked: bool) -> bool {
        if self.can_moderate() {
            return true;
        }
        self.can_post() && !thread_locked && self.user_id == Some(author_id)
    }

    pub fn can_ban_target(&self, target_is_admin: bool, target_is_moderator: bool) -> bool {
        if !self.can_moderate() || target_is_admin {
            return false;
        }
        if target_is_moderator && !self.is_admin {
            return false;
        }
        true
    }
}

pub fn normalize_view_access(raw: &str) -> &'static str {
    match raw.trim() {
        "members" => "members",
        "staff" => "staff",
        "admin" => "admin",
        _ => "everyone",
    }
}

pub fn normalize_write_access(raw: &str) -> &'static str {
    match raw.trim() {
        "staff" => "staff",
        "admin" => "admin",
        "locked" | "none" => "locked",
        _ => "members",
    }
}

#[cfg(test)]
mod tests {
    use super::Actor;

    #[test]
    fn enforces_role_and_edit_permissions() {
        let guest = Actor::default();
        assert!(!guest.can_post());
        assert!(!guest.can_moderate());
        assert!(!guest.can_edit_post(1, false));

        let member = Actor {
            user_id: Some(5),
            is_admin: false,
            is_moderator: false,
            is_forum_moderator: false,
            is_banned: false,
        };
        assert!(member.can_post());
        assert!(member.can_edit_post(5, false));
        assert!(!member.can_edit_post(5, true));
        assert!(!member.can_edit_post(6, false));
        assert!(!member.can_moderate());

        let banned_member = Actor {
            is_banned: true,
            ..member
        };
        assert!(!banned_member.can_post());
        assert!(!banned_member.can_edit_post(5, false));

        let moderator = Actor {
            user_id: Some(2),
            is_admin: false,
            is_moderator: true,
            is_forum_moderator: false,
            is_banned: false,
        };
        assert!(moderator.can_moderate());
        assert!(!moderator.can_admin());
        assert!(moderator.can_edit_post(99, true));
        assert!(moderator.can_ban_target(false, false));
        assert!(!moderator.can_ban_target(false, true));
        assert!(!moderator.can_ban_target(true, false));

        let admin = Actor {
            user_id: Some(1),
            is_admin: true,
            is_moderator: false,
            is_forum_moderator: false,
            is_banned: false,
        };
        assert!(admin.can_admin());
        assert!(admin.can_ban_target(false, true));
        assert!(!admin.can_ban_target(true, false));

        // Category/node visibility & write permissions
        assert!(guest.can_view_access("everyone"));
        assert!(!guest.can_view_access("members"));
        assert!(!guest.can_view_access("staff"));
        assert!(!guest.can_write_access("members"));

        assert!(member.can_view_access("members"));
        assert!(!member.can_view_access("staff"));
        assert!(member.can_write_access("members"));
        assert!(!member.can_write_access("staff"));
        assert!(!member.can_write_access("locked"));

        assert!(moderator.can_view_access("staff"));
        assert!(!moderator.can_view_access("admin"));
        assert!(moderator.can_write_access("staff"));
        assert!(!moderator.can_write_access("admin"));
        assert!(!moderator.can_write_access("locked"));

        assert!(admin.can_view_access("admin"));
        assert!(admin.can_write_access("admin"));
        assert!(!admin.can_write_access("locked"));
    }
}
