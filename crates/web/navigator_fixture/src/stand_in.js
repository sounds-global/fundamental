// A stand-in for an app's island bundle: the shape the island bootstrap expects of one, with
// no wasm behind it. It records on the page, in `window.__standIn.hydrated`, the name of each
// island the bootstrap asked it to bring to life, in the order it was asked, and in
// `window.__standIn.disposed` the name of each island the bootstrap disposed.
//
// `window.__standIn.steps` records both in one list, in the order they happened, each as
// `"hydrated <name>"` or `"disposed <name>"`, followed by ` (nested)` when the island sits in
// another island's children and by ` (detached)` when its element was not in the page then.
//
// The island `FailingIsland` throws as it is brought to life, once it is recorded, as a real
// island whose hydration fails does.
//
// The fixture appends one export per island, named by the component id the server writes:
// `export const <id> = island("<name>");`.
const hydrated = [];
const disposed = [];
const steps = [];
window.__standIn = { hydrated, disposed, steps };

// The islands that throw as they are brought to life.
const FAILING = new Set(["FailingIsland"]);

// The line `steps` records for `step` of the island `name`, whose element is `el`.
const describe = (step, name, el) => {
  let line = `${step} ${name}`;
  if (el.parentElement && el.parentElement.closest("leptos-island")) line += " (nested)";
  if (!el.isConnected) line += " (detached)";
  return line;
};

// The owner the island being brought to life starts beneath, as a real bundle's.
let entered = null;

const island = (name) => (el) => {
  hydrated.push(name);
  steps.push(describe("hydrated", name, el));
  if (entered) {
    entered.name = name;
    entered.el = el;
  }
  if (FAILING.has(name)) {
    throw new Error(`the stand-in's ${name} refuses to come to life`);
  }
};

// The owner the bootstrap makes for each island, which a real bundle exports from
// `fundamental_web`: it names the island it owns, and records it when disposed.
export class FundamentalIslandOwner {
  constructor() {
    this.previous = entered;
  }

  enter() {
    entered = this;
  }

  leave() {
    entered = this.previous;
  }

  dispose() {
    disposed.push(this.name);
    steps.push(describe("disposed", this.name, this.el));
  }
}

// The bootstrap's `mod.default({ module_or_path })`: a real bundle fetches and starts its wasm.
// The stand-in fetches the preloaded wasm too, so the preload is used and the request is seen.
export default async function init({ module_or_path }) {
  const response = await fetch(module_or_path);
  if (!response.ok) {
    throw new Error(`the stand-in's wasm was answered ${response.status}`);
  }
}

// The bundle's `hydrate` export, which a real bundle uses to make the islands' root owner.
export function hydrate() {}
