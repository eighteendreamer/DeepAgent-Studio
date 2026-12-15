const assert = require("node:assert/strict");
const test = require("node:test");
const { loadTypeScript } = require("./audit-workflow-contract.cjs");

test("1000 rows grow in batches and changing the filter resets the window", () => {
  let state;
  const { useListBatch } = loadTypeScript("../src/components/ui/ListBatch.tsx", {
    react: {
      useState: initial => [state ??= initial, next => { state = typeof next === "function" ? next(state) : next; }],
      useMemo: compute => compute(),
    },
    "react-i18next": {},
    "../shadcn/button": {},
  });
  const items = Array.from({ length: 1000 }, (_, index) => index);
  let batch = useListBatch(items);
  assert.equal(batch.rows.length, 30);
  while (batch.more) {
    const before = batch.rows.length;
    batch.more.props.onClick();
    batch = useListBatch(items);
    assert.equal(batch.rows.length, Math.min(1000, before + 30));
  }
  assert.deepEqual(batch.rows, items);
  useListBatch(items, "filter");
  assert.equal(useListBatch(items, "filter").rows.length, 30);
  assert.equal(useListBatch(items.slice(0, 3), "filter").more, null);
});
