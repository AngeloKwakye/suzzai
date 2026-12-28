use serde::{Deserialize, Serialize};

/// What a member may do in an organization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Everything, including managing other owners.
    Owner,
    /// Manages applications, keys and members, but not owners.
    Admin,
    /// Can view the organization.
    Member,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    /// Whether this role may change applications, keys, invitations and members.
    pub fn can_manage(self) -> bool {
        matches!(self, Self::Owner | Self::Admin)
    }

    /// Whether this role may give someone `other`, or change or remove a
    /// person who has it.
    pub fn can_assign(self, other: Self) -> bool {
        match self {
            Self::Owner => true,
            Self::Admin => other != Self::Owner,
            Self::Member => false,
        }
    }
}

impl TryFrom<String> for Role {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "owner" => Ok(Self::Owner),
            "admin" => Ok(Self::Admin),
            "member" => Ok(Self::Member),
            _ => Err(format!("unknown role {value:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Role::{self, Admin, Member, Owner};

    #[test]
    fn only_owners_can_assign_owners_and_members_assign_nobody() {
        let allowed = |actor: Role| [Owner, Admin, Member].map(|role| actor.can_assign(role));
        assert_eq!(allowed(Owner), [true, true, true]);
        assert_eq!(allowed(Admin), [false, true, true]);
        assert_eq!(allowed(Member), [false, false, false]);
    }
}
