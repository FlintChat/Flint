"""Offline tests of the audit probe. No client, database or container is started."""

import asyncio
import io
import json
import os
import unittest
from contextlib import redirect_stdout
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock, patch

with patch.dict(os.environ, {"ORBITCHAT_AUDIT_PASSWORD": "offline-only"}):
    import benchmark


class StageAccountingTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.client = AsyncMock()
        self.db = AsyncMock()
        self.db.fetchrow.return_value = {"active": 3, "connections": 7}
        self.output = io.StringIO()
        self.enterContext(redirect_stdout(self.output))
        self.enterContext(patch.object(benchmark, "RUN_ID", "offline"))
        self.enterContext(patch.object(benchmark, "RUN", "trial"))
        self.enterContext(patch.object(benchmark, "SAMPLES", 2))

    def records(self):
        return [json.loads(row) for row in self.output.getvalue().splitlines()]

    async def test_get_reports_actual_status_count_throughput_and_nearest_rank_p95(self):
        self.client.get.return_value = SimpleNamespace(status_code=200)
        # 20 durations of 1..20 milliseconds, with 0.5 seconds for the whole stage.
        ticks = [0.0]
        for n in range(1, 21):
            start = (n - 1) / 50
            ticks.extend([start, start + n / 1000])
        ticks.append(0.5)
        clock = SimpleNamespace(perf_counter=Mock(side_effect=ticks))
        with (
            patch.object(benchmark, "time", clock),
            patch.object(benchmark, "SAMPLES", 20),
        ):
            await benchmark.stage(self.client, self.db, "/items", {"viewer": "member"}, "GET", 1, 3)
        [sample] = self.records()
        self.assertEqual(sample["kind"], "http")
        self.assertEqual(sample["run_id"], "offline")
        self.assertEqual(sample["counts"], {"200": 20})
        self.assertAlmostEqual(sample["median_ms"], 10.5)
        self.assertAlmostEqual(sample["p95_ms"], 19.0)
        self.assertEqual(sample["req_s"], 40.0)
        self.assertEqual(sample["pg_activity"][0], {"active": 3, "connections": 7})
        self.assertEqual(self.client.get.await_count, 20)
        self.client.get.assert_awaited_with(
            "/api/v1/items", headers={"viewer": "member"}, params={"limit": 50}
        )
        self.db.fetch.assert_not_awaited()

    async def test_post_reserves_unique_keys_and_waits_for_both_recipients_before_reporting(self):
        arrived = asyncio.Event()
        waiting = 0

        async def post(*args, **kwargs):
            nonlocal waiting
            waiting += 1
            if waiting == 2:
                arrived.set()
            await arrived.wait()
            return SimpleNamespace(status_code=201)

        self.client.post.side_effect = post
        self.db.fetch.side_effect = [
            [{"ms": 4}, {"ms": 8}],
            [{"ms": 4}, {"ms": 8}, {"ms": 1}, {"ms": None}],
            [{"ms": 4}, {"ms": 8}, {"ms": 1}, {"ms": 6}],
        ]
        headers = {"viewer": "owner"}
        async with asyncio.timeout(3):
            await benchmark.stage(self.client, self.db, "/items", headers, "POST", 2, 4)
        self.assertEqual(headers, {"viewer": "owner"})
        calls = self.client.post.await_args_list
        self.assertEqual(len(calls), 2)
        for index, request in enumerate(calls):
            self.assertEqual(request.args, ("/api/v1/items",))
            self.assertEqual(
                request.kwargs["headers"]["Idempotency-Key"], f"audit-trial-2-4-{index}"
            )
            self.assertEqual(request.kwargs["headers"]["viewer"], "owner")
            self.assertTrue(
                request.kwargs["json"]["content"].startswith(f"audit fixture message {index} ")
            )
        self.assertEqual(self.db.fetch.await_count, 3)
        periods = [call.args[1:] for call in self.db.fetch.await_args_list]
        self.assertEqual(len(set(periods)), 1)
        self.assertLess(periods[0][0], periods[0][1])
        request_sample, lag_sample = self.records()
        self.assertEqual(request_sample["counts"], {"201": 2})
        self.assertEqual(lag_sample["kind"], "outbox")
        self.assertEqual(lag_sample["ms"], [1, 4, 6, 8])
        self.assertEqual(lag_sample["median_ms"], 5)
        self.assertEqual(lag_sample["p95_ms"], 8)
        self.assertEqual(lag_sample["pending"], 0)
        self.assertEqual(lag_sample["published"], 4)

    async def test_partial_http_failure_retains_counts_and_does_not_report_outbox_success(self):
        self.client.post.side_effect = [
            SimpleNamespace(status_code=201),
            SimpleNamespace(status_code=429),
        ]
        with self.assertRaisesRegex(RuntimeError, "Unexpected statuses in POST"):
            await benchmark.stage(self.client, self.db, "/items", {}, "POST", 1, 1)
        [sample] = self.records()
        self.assertEqual(sample["counts"], {"201": 1, "429": 1})
        self.db.fetch.assert_not_awaited()

    async def test_undrained_and_missing_outbox_rows_report_only_published_samples(self):
        self.client.post.return_value = SimpleNamespace(status_code=201)
        for rows, published, pending, median, p95 in [
            ([], 0, 0, None, None),
            ([{"ms": 7}, {"ms": None}, {"ms": 3}, {"ms": None}], 2, 2, 5, 7),
        ]:
            with (
                self.subTest(rows=rows),
                patch.object(benchmark, "asyncio", wraps=asyncio, sleep=AsyncMock()),
            ):
                self.db.fetch.reset_mock()
                self.db.fetch.return_value = rows
                with self.assertRaisesRegex(RuntimeError, "undrained batch"):
                    await benchmark.stage(self.client, self.db, "/items", {}, "POST", 1, 1)
                self.assertEqual(self.db.fetch.await_count, 150)
                lag = self.records()[-1]
                self.assertEqual(lag["kind"], "outbox")
                self.assertEqual(lag["rows"], len(rows))
                self.assertEqual(lag["published"], published)
                self.assertEqual(lag["pending"], pending)
                self.assertEqual(lag["median_ms"], median)
                self.assertEqual(lag["p95_ms"], p95)

    async def test_transport_failure_stops_and_joins_the_sampler_no_partial_batch_is_emitted(self):
        finished = asyncio.Event()

        async def sampler(db, stop, samples):
            await stop.wait()
            finished.set()

        self.client.get.side_effect = OSError("scripted transport failure")
        with (
            patch.object(benchmark, "activity", sampler),
            self.assertRaisesRegex(OSError, "transport failure"),
        ):
            await benchmark.stage(self.client, self.db, "/items", {}, "GET", 1, 1)
        self.assertTrue(finished.is_set())
        self.assertEqual(self.records(), [])

    async def test_status_mismatch_never_decodes_or_echoes_the_response_body(self):
        response = Mock(status_code=403)
        self.client.request.return_value = response
        with self.assertRaisesRegex(RuntimeError, "^GET returned 403$"):
            await benchmark.json_request(self.client, "GET", "/users/me", 200)
        response.json.assert_not_called()
        self.client.request.assert_awaited_once_with("GET", "/api/v1/users/me")

    async def test_plan_emits_three_distinct_first_rows_and_reuses_bound_parameters(self):
        self.db.fetchval.side_effect = [
            json.dumps([{"Execution Time": ms}, {"unrelated": True}]) for ms in (3, 1, 5)
        ]
        await benchmark.plan(self.db, "probe", "SELECT $1::integer", 7)
        self.assertEqual([row["trial"] for row in self.records()], [1, 2, 3])
        self.assertEqual([row["plan"]["Execution Time"] for row in self.records()], [3, 1, 5])
        for call in self.db.fetchval.await_args_list:
            self.assertEqual(
                call.args, ("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT $1::integer", 7)
            )


class OfflineScheduleTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.db = AsyncMock()
        self.monitor = AsyncMock()
        self.client = AsyncMock()
        self.client.__aenter__.return_value = self.client
        self.client.request.side_effect = self.response
        self.channel = "00000000-0000-0000-0000-000000000003"
        self.owner = "00000000-0000-0000-0000-000000000001"
        self.db.fetchrow.return_value = {"created_at": "cursor-time", "id": "cursor-id"}
        self.db.fetchval.return_value = 22
        self.stage = AsyncMock()
        self.plan = AsyncMock()
        self.output = io.StringIO()
        self.enterContext(redirect_stdout(self.output))
        self.connect = AsyncMock(side_effect=[self.db, self.monitor])
        self.factory = Mock(return_value=self.client)
        settings = SimpleNamespace(database_url="postgresql+asyncpg://offline/fixture")
        self.enterContext(
            patch.multiple(
                benchmark,
                Settings=Mock(return_value=settings),
                api_target=Mock(return_value={"host": "offline"}),
                asyncpg=SimpleNamespace(connect=self.connect),
                httpx2=SimpleNamespace(AsyncClient=self.factory, Limits=Mock()),
                stage=self.stage,
                plan=self.plan,
                ROWS=12,
                REPEATS=2,
                SAMPLES=5,
                FIXTURE_PASSWORD="offline-only",
                RUN="local",
                RUN_ID="schedule",
            )
        )

    def response(self, method, path, **kwargs):
        if path == "/api/v1/auth/register":
            body = {"access_token": kwargs["json"]["display_name"]}
        else:
            body = {
                "/api/v1/users/me": {"id": self.owner},
                "/api/v1/servers": {"id": "server"},
                "/api/v1/servers/server/channels": {"id": self.channel},
                "/api/v1/servers/server/invites": {"code": "invite"},
                "/api/v1/invites/invite/join": {},
                f"/api/v1/channels/{self.channel}/messages?limit=50": {"next_cursor": "next"},
            }[path]
        status = 200 if method == "GET" or path.endswith("/join") else 201
        return SimpleNamespace(status_code=status, json=lambda: body)

    def verify_shutdown(self):
        self.client.__aexit__.assert_awaited_once()
        self.db.close.assert_awaited_once()
        self.monitor.close.assert_awaited_once()

    async def test_schedule_separates_readers_and_writers_and_reuses_the_deep_cursor(self):
        await benchmark.main()
        self.verify_shutdown()
        self.assertEqual(
            [call.args for call in self.connect.await_args_list],
            [("postgresql://offline/fixture",)] * 2,
        )
        self.assertFalse(self.factory.call_args.kwargs["trust_env"])
        path = f"/channels/{self.channel}/messages"
        scope = f"c:{self.channel}"
        calls = self.client.request.await_args_list
        self.assertEqual(
            [call.kwargs["json"]["username"] for call in calls[:2]],
            ["audit.owner.local", "audit.member.local"],
        )
        self.assertEqual(calls[6].args, ("POST", "/api/v1/invites/invite/join"))
        self.assertEqual(calls[6].kwargs["headers"], {"Authorization": "Bearer member"})
        self.assertEqual(len(calls[7:]), 8)
        for warmup in calls[7:]:
            self.assertEqual(warmup.args, ("GET", f"/api/v1{path}?limit=50"))
            self.assertEqual(warmup.kwargs["headers"], {"Authorization": "Bearer member"})
        seed = self.db.execute.await_args_list[0].args
        self.assertEqual(
            (str(seed[1]), str(seed[2]), seed[3], seed[4]), (self.owner, self.channel, scope, 12)
        )
        self.assertEqual(self.db.fetchrow.await_args.args[1:], (scope, 10))
        schedule = []
        for call in self.stage.await_args_list:
            client, monitor, target, headers, method, workers, trial = call.args
            self.assertIs(client, self.client)
            self.assertIs(monitor, self.monitor)
            self.assertEqual(target, path)
            schedule.append((headers["Authorization"], method, workers, trial))
        self.assertEqual(
            schedule,
            [
                ("Bearer member", "GET", 1, 1),
                ("Bearer member", "GET", 1, 2),
                ("Bearer member", "GET", 8, 1),
                ("Bearer member", "GET", 8, 2),
                ("Bearer owner", "POST", 1, 1),
                ("Bearer owner", "POST", 1, 2),
                ("Bearer owner", "POST", 8, 1),
                ("Bearer owner", "POST", 8, 2),
            ],
        )
        plans = {call.args[1]: call.args[3:] for call in self.plan.await_args_list}
        self.assertEqual(
            plans,
            {
                "history-first": (scope,),
                "history-deep-disjunction": (scope, "cursor-time", "cursor-id"),
                "history-deep-tuple-hypothesis": (scope, "cursor-time", "cursor-id"),
                "search-selective": (scope, "%uniquefixtureword%"),
                "outbox-discovery": (),
            },
        )
        fixture, complete = [json.loads(row) for row in self.output.getvalue().splitlines()]
        self.assertEqual(fixture["kind"], "fixture")
        self.assertEqual(fixture["deep_cursor_offset"], 10)
        self.assertEqual(fixture["requests"], 5)
        self.assertEqual(complete["kind"], "complete")
        self.assertEqual(complete["total_messages"], 22)
        self.assertNotIn("offline-only", self.output.getvalue())

    async def test_failed_stage_closes_both_resources_and_never_emits_completion(self):
        self.stage.side_effect = OSError("scripted stage failure")
        with self.assertRaisesRegex(OSError, "scripted stage failure"):
            await benchmark.main()
        self.verify_shutdown()
        self.stage.assert_awaited_once()
        self.plan.assert_not_awaited()
        self.db.fetchval.assert_not_awaited()
        self.assertEqual(
            [json.loads(r)["kind"] for r in self.output.getvalue().splitlines()], ["fixture"]
        )
