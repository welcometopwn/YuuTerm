import { test } from "node:test";
import assert from "node:assert/strict";
import {
  defaultStatistics,
  sessionStatistics,
  moveMetric,
  counterRate,
  memoryPair,
  networkRate,
  statisticsEnabled,
  statisticsRetryDelay,
} from "../ui/statistics-format.ts";

test("memory values share the unit selected by total host RAM", () => {
  assert.equal(
    memoryPair(512 * 1024 ** 2, 3 * 1024 ** 3, "de-AT"),
    "0,50 GiB / 3,00 GiB",
  );
  assert.equal(
    memoryPair(64 * 1024 ** 2, 512 * 1024 ** 2, "en-US"),
    "64.00 MiB / 512.00 MiB",
  );
  assert.equal(memoryPair(0, 1024 ** 3, "de-AT"), "0,00 GiB / 1,00 GiB");
});
test("network units stay explicit and use decimal bytes versus bits", () => {
  assert.equal(networkRate(125_000, "Megabytes"), "0.13 MB/s");
  assert.equal(networkRate(125_000, "Kilobytes"), "125.0 kB/s");
  assert.equal(networkRate(125_000, "Megabits"), "1.00 Mbit/s");
  assert.equal(networkRate(null, "Megabytes"), "—");
  assert.equal(networkRate(0, "Megabytes"), "0.00 MB/s");
});
test("explicit session choice overrides either global default; null inherits", () => {
  assert.equal(statisticsEnabled(null, true), true);
  assert.equal(statisticsEnabled(null, false), false);
  assert.equal(statisticsEnabled(false, true), false);
  assert.equal(statisticsEnabled(true, false), true);
});

test("failed statistics samples back off but keep polling", () => {
  assert.equal(statisticsRetryDelay(1, 1000), 1000);
  assert.equal(statisticsRetryDelay(2, 1000), 2000);
  assert.equal(statisticsRetryDelay(4, 1000), 8000);
  assert.equal(statisticsRetryDelay(6, 1000), 30000);
  assert.equal(statisticsRetryDelay(500, 1000), 30000);
  assert.equal(statisticsRetryDelay(1, 5000), 5000);
});

test("statistics inherit the full layout, keep legacy exclusions and isolate overrides", () => {
  const global = {
    ...defaultStatistics,
    interval: 10,
    compact: true,
    enabled: false,
  };
  const profile = { statistics_enabled: null };
  assert.deepEqual(sessionStatistics(global, profile), global);
  const legacy = sessionStatistics(global, {
    ...profile,
    statistics_hidden: ["Memory"],
  });
  assert.ok(!legacy.enabled && !legacy.metrics.includes("Memory"));
  const custom = { ...defaultStatistics, interval: 5 };
  assert.deepEqual(
    sessionStatistics(global, {
      statistics_enabled: true,
      statistics_custom: custom,
    }),
    custom,
  );
  assert.deepEqual(
    sessionStatistics(global, {
      statistics_enabled: null,
      statistics_custom: custom,
    }),
    global,
  );
  assert.equal(
    sessionStatistics(global, {
      statistics_enabled: false,
      statistics_custom: custom,
    }).enabled,
    false,
  );
});
test("metric moves preserve order and leave defaults intact", () => {
  const items = defaultStatistics.metrics;
  assert.deepEqual(moveMetric(items, 0, 2).slice(0, 3), [
    "Cpu",
    "Memory",
    "Host",
  ]);
  assert.equal(moveMetric(items, 2, -1), items);
  assert.equal(items[0], "Host");
});
test("auto units scale rates and counters never turn resets into traffic", () => {
  assert.equal(networkRate(42, "Auto"), "42 B/s");
  assert.equal(networkRate(1234, "Auto"), "1.2 kB/s");
  assert.equal(networkRate(1250000, "Auto"), "1.25 MB/s");
  assert.equal(networkRate(2e9, "Auto"), "2.00 GB/s");
  assert.equal(counterRate(100, 300, 2), 100);
  assert.equal(counterRate(300, 100, 2), null);
  assert.equal(counterRate(null, 100, 2), null);
  assert.equal(counterRate(0, 100, 0), null);
});
