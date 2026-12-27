"""Bind push registrations to a device session."""

import sqlalchemy as sa
from alembic import op

revision = "20261227_0022"
down_revision = "20261220_0021"


def upgrade() -> None:
    op.add_column("push_subscriptions", sa.Column("session_id", sa.Uuid(), nullable=True))
    # Legacy rows have no trustworthy token-to-session mapping. Invalidate them
    # and require each active device to register again under its current session.
    op.execute(sa.text("DELETE FROM push_subscriptions"))
    op.alter_column("push_subscriptions", "session_id", nullable=False)
    op.create_foreign_key(
        "fk_push_subscriptions_session",
        "push_subscriptions",
        "device_sessions",
        ["session_id"],
        ["id"],
        ondelete="CASCADE",
    )
    op.create_index("ix_push_subscriptions_session", "push_subscriptions", ["session_id"])


def downgrade() -> None:
    op.drop_index("ix_push_subscriptions_session", table_name="push_subscriptions")
    op.drop_constraint("fk_push_subscriptions_session", "push_subscriptions", type_="foreignkey")
    op.drop_column("push_subscriptions", "session_id")
