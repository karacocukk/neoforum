#[derive(Debug, Clone, Copy, Default)]
pub struct Actor {
    pub user_id: Option<i64>,
    pub is_admin: bool,
    pub is_moderator: bool,
    pub is_banned: bool,
}

impl Actor {
    pub fn can_post(&self) -> bool {
        self.user_id.is_some() && !self.is_banned
    }

    pub fn can_moderate(&self) -> bool {
        !self.is_banned && (self.is_admin || self.is_moderator)
    }

    pub fn can_admin(&self) -> bool {
        !self.is_banned && self.is_admin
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
            is_banned: false,
        };
        assert!(admin.can_admin());
        assert!(admin.can_ban_target(false, true));
        assert!(!admin.can_ban_target(true, false));
    }
}
