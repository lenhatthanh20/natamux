"use strict";
// What the New task form reads from the Mac: projects, agents and labels (GET /new-task), then per
// project its settings, skills and local branches, and the branches of origin after them.
(() => {
const enc = encodeURIComponent;

// api is NxSession.api. changed(repo) runs when a read of that project answers; unauth() after a 401.
function loader({ api, changed, unauth }) {
  let cache = new Map();
  const form = async () => {
    const r = await api("/new-task");
    if (r.status === 401) unauth();
    return r.ok && r.j && Array.isArray(r.j.repos) ? r.j : null;
  };
  // undefined: still loading; null: the read failed. Each project is read once per open of the form.
  function project(id) {
    if (cache.has(id)) return cache.get(id);
    const p = { settings: undefined, skills: undefined, branches: undefined, remote: undefined }, own = cache;
    cache.set(id, p);
    const read = async (key, path, pick) => {
      const r = await api(path);
      if (own !== cache) return; // the form was opened again meanwhile
      if (r.status === 401) { unauth(); return; }
      p[key] = r.ok && r.j ? pick(r.j) : null;
      changed(id);
    };
    read("settings", `/repos/${enc(id)}/settings`, (j) => j.settings || {});
    read("skills", `/repos/${enc(id)}/skills`, (j) => (Array.isArray(j.skills) ? j.skills : []));
    // origin is asked over the network, so its list comes after the local one.
    read("branches", `/git/branches?repo=${enc(id)}`, (j) => j)
      .then(() => read("remote", `/git/remote-branches?repo=${enc(id)}`, (j) => (Array.isArray(j.branches) ? j.branches : [])));
    return p;
  }
  const reset = () => { cache = new Map(); };
  return { form, project, reset };
}

window.NxNewData = { loader };
})();
