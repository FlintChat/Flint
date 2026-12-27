from __future__ import annotations

import asyncio
import contextlib
import json
import logging
from datetime import UTC, datetime
from typing import TYPE_CHECKING, Any, cast
from uuid import UUID

from google.auth.transport.requests import AuthorizedSession
from google.oauth2 import service_account
from sqlalchemy import delete, select
from sqlalchemy.ext.asyncio import AsyncSession

from orbitchat.config import Settings
from orbitchat.db.models import DeviceSession, PushSubscription
from orbitchat.realtime.authorization import project_event
from orbitchat.realtime.schemas import RealtimeEvent

if TYPE_CHECKING:
    from orbitchat.db.session import Database

logger = logging.getLogger(__name__)
_SCOPE = "https://www.googleapis.com/auth/firebase.messaging"


class FirebasePush:
    """Best-effort FCM sender. Missing credentials deliberately disables push.

    Delivery remains optional and must never block durable realtime publication.
    """

    def __init__(self, settings: Settings, database: Database | None = None) -> None:
        self.project_id = settings.fcm_project_id
        self.database = database
        self._queue: asyncio.Queue[tuple[UUID, RealtimeEvent]] = asyncio.Queue(maxsize=256)
        self._workers: list[asyncio.Task[None]] = []
        self._session: AuthorizedSession | None = None
        raw = settings.fcm_service_account_json
        if self.project_id and raw:
            try:
                info = json.loads(raw.get_secret_value())
                credentials = service_account.Credentials.from_service_account_info(
                    info, scopes=[_SCOPE]
                )
                self._session = AuthorizedSession(credentials)
            except (ValueError, TypeError, KeyError):
                logger.exception("fcm_credentials_invalid")

    @property
    def enabled(self) -> bool:
        return bool(self.project_id and self._session)

    async def start(self) -> None:
        if not self.enabled or self.database is None or self._workers:
            return
        self._workers = [
            asyncio.create_task(self._run_worker(), name=f"orbitchat-fcm-{index}")
            for index in range(2)
        ]

    async def close(self) -> None:
        if not self._workers:
            return
        with contextlib.suppress(TimeoutError):
            await asyncio.wait_for(self._queue.join(), timeout=2)
        workers, self._workers = self._workers, []
        for worker in workers:
            worker.cancel()
        await asyncio.gather(*workers, return_exceptions=True)

    def enqueue(self, recipient: UUID, event: RealtimeEvent) -> bool:
        if not self.enabled or self.database is None:
            return False
        try:
            self._queue.put_nowait((recipient, event))
        except asyncio.QueueFull:
            logger.warning("fcm_delivery_queue_full", extra={"recipient": str(recipient)})
            return False
        return True

    async def _run_worker(self) -> None:
        if self.database is None:
            return
        while True:
            recipient, event = await self._queue.get()
            try:
                async with self.database.sessions() as session:
                    projected = await project_event(session, recipient, event)
                    if projected.type == event.type:
                        await self.deliver(session, recipient, projected)
            except Exception:
                logger.exception("fcm_delivery_worker_failed", extra={"recipient": str(recipient)})
            finally:
                self._queue.task_done()

    async def deliver(self, session: AsyncSession, recipient: UUID, event: RealtimeEvent) -> None:
        if not self.enabled or event.type != "message.created":
            return
        raw_message = event.data.get("message")
        if not isinstance(raw_message, dict):
            return
        message = cast(dict[str, Any], raw_message)
        if message.get("author_id") == str(recipient):
            return
        conversation = str(message.get("direct_conversation_id") or "")
        message_id = str(message.get("id") or "")
        rows = list(
            (
                await session.scalars(
                    select(PushSubscription)
                    .join(DeviceSession, DeviceSession.id == PushSubscription.session_id)
                    .where(
                        PushSubscription.user_id == recipient,
                        DeviceSession.user_id == recipient,
                        DeviceSession.revoked_at.is_(None),
                        DeviceSession.expires_at > datetime.now(UTC),
                    )
                )
            ).all()
        )
        for subscription in rows:
            ok = await asyncio.to_thread(self._send, subscription.token, conversation, message_id)
            if ok is False:
                await session.execute(
                    delete(PushSubscription).where(PushSubscription.id == subscription.id)
                )

    def _send(self, token: str, conversation: str, message_id: str) -> bool | None:
        if self._session is None or self.project_id is None:
            return None
        payload: dict[str, Any] = {
            "message": {
                "token": token,
                # Data-only delivery prevents FCM or the OS from displaying private message
                # text before the app can re-check the current authenticated session.
                "data": {"conversation_id": conversation, "message_id": message_id},
                "android": {
                    "priority": "HIGH",
                    "notification": {
                        "channel_id": "flint_messages",
                        "visibility": "PRIVATE",
                    },
                },
            }
        }
        url = f"https://fcm.googleapis.com/v1/projects/{self.project_id}/messages:send"
        try:
            response = self._session.post(url, json=payload, timeout=8)
            if response.status_code in (200, 201):
                return True
            if response.status_code == 404 or (
                response.status_code == 400 and "UNREGISTERED" in response.text
            ):
                return False
            logger.warning(
                "fcm_send_failed status=%s body=%s", response.status_code, response.text[:240]
            )
        except Exception:
            logger.exception("fcm_send_error")
        return None
