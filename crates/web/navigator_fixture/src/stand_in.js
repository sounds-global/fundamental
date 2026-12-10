// A stand-in for an app's island bundle: the shape the island bootstrap expects of one, with
// no wasm behind it. It records on the page, in `window.__standIn.hydrated`, the name of each
// island the bootstrap asked it to bring to life, in the order it was asked.
//
// The fixture appends one export per island, named by the component id the server writes:
// `export const <id> = island("<name>");`.
const hydrated = [];
window.__standIn = { hydrated };

const island = (name) => () => {
  hydrated.push(name);
};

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
