function helios_walk(start, path) {
  // Follows a path such as "grid.cells.*.*.value" through what is there. A star means every item. Only plain values come back.
  let all = [start];
  for (const step of path ? path.split(".") : [])
    all = all.flatMap(one => one == null ? [null] : step === "*" ? (Array.isArray(one) ? one : Object.values(one)) : [one[step]]).slice(0, 10000);
  return all.flat().slice(0, 10000).map(one => ["string", "number", "boolean"].includes(typeof one) ? one : null);
}
