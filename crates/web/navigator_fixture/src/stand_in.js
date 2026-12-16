// A stand-in for an app's island bundle: the shape the island bootstrap expects of one, with
// no wasm behind it. It records on the page, in `window.__standIn.hydrated`, the name of each
// island the bootstrap asked it to bring to life, in the order it was asked, and in
// `window.__standIn.disposed` the name of each island the bootstrap disposed.
//
// The fixture appends one export per island, named by the component id the server writes:
// `export const <id> = island("<name>");`.
const hydrated = [];
const disposed = [];
window.__standIn = { hydrated, disposed };

// The owner the island being brought to life starts beneath, as a real bundle's.
let entered = null;

const island = (name) => () => {
  hydrated.push(name);
  if (entered) entered.name = name;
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
