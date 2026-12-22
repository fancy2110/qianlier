// Evaluated in a fresh, host-free realm. Rust validates the complete result.
(input, run) => {
  "use strict";
  const data = JSON.parse(input);
  const string = v => {
    if (typeof v !== "string") throw TypeError();
    return v;
  };
  const decode = s => decodeURIComponent(s.replace(/\+/g, " "));
  const encode = s => encodeURIComponent(s).replace(/%20/g, "+");
  const parse = raw => raw ? raw.split("&").map(part => {
    const [k, ...v] = part.split("=");
    return [decode(k), decode(v.join("=")), part];
  }) : [];
  const join = rows => rows.map(([k,v,raw]) => raw ?? encode(k)+"="+encode(v)).join("&");
  const pairs = values => {
    if (!values || typeof values !== "object") throw TypeError();
    const rows = Array.isArray(values) ? values : Object.entries(values);
    return rows.map(row => {
      if (!Array.isArray(row) || row.length !== 2) throw TypeError();
      return [string(row[0]), string(row[1])];
    });
  };
  function collection(read, write, fold = false) {
    const same = (a,b) => fold ? a.toLowerCase() === string(b).toLowerCase() : a === string(b);
    return Object.freeze({
      entries: () => read().map(([k,v]) => [k,v]),
      getAll: key => read().filter(([k]) => same(k,key)).map(([,v]) => v),
      get(key) { return this.getAll(key)[0]; },
      delete(key) { write(read().filter(([k]) => !same(k,key))); },
      append(key, value) { write([...read(), [string(key), string(value)]]); },
      set(key, value) {
        const rows = read(), at = rows.findIndex(([k]) => same(k,key));
        const rest = rows.filter(([k]) => !same(k,key));
        rest.splice(at < 0 ? rest.length : at, 0, [string(key), string(value)]);
        write(rest);
      }
    });
  }
  const headers = collection(() => data.headers, rows => data.headers = rows, true);
  const cookies = collection(
    () => headers.getAll("cookie").flatMap(h => h.split(";").map(c => {
      const [k,...v] = c.trim().split("=");
      return [k,v.join("=")];
    })),
    rows => {
      if (!rows.length) return headers.delete("cookie");
      headers.set("cookie", rows.map(([k,v]) => {
        if (!k || /[;=\s]/.test(k) || v.includes(";")) throw TypeError();
        return k+"="+v;
      }).join("; "));
    }
  );
  let scheme, host, port, path, search;
  function url(value) {
    const parts = /^(https?):\/\/(\[[^\]]+\]|[^\/?#:]+)(?::(\d+))?(\/[^?#]*)?(\?[^#]*)?$/.exec(string(value));
    if (!parts) throw TypeError();
    [,scheme,host,port="",path="/",search=""] = parts;
  }
  url(data.url);
  function query(rows) { search = rows.length ? "?"+join(rows) : ""; }
  const params = collection(() => parse(search.slice(1)), query);
  let body = null;
  function bytes() {
    if (data.bytes === null) throw TypeError();
    return data.bytes;
  }
  function text() {
    return decodeURIComponent(bytes().map(b => "%"+b.toString(16).padStart(2,"0")).join(""));
  }
  function setText(value, type) {
    bytes();
    body = string(value);
    data.bytes = Array.from(unescape(encodeURIComponent(body)), c => c.charCodeAt(0));
    if (type) headers.set("content-type",type);
  }
  const form = collection(() => parse(text()), rows => setText(join(rows),"application/x-www-form-urlencoded"));
  const request = Object.seal({
    method: data.method,
    get url() { return scheme+"://"+host+(port ? ":"+port : "")+path+search; },
    set url(v) { url(v); },
    get scheme() { return scheme; }, set scheme(v) { scheme = string(v); },
    get host() { return host; }, set host(v) { host = string(v); },
    get port() { return port; }, set port(v) { port = String(v); },
    get path() { return path; }, set path(v) {
      if (!string(v).startsWith("/") || /[?#]/.test(v)) throw TypeError();
      path = v;
    },
    get search() { return search; }, set search(v) {
      search = string(v) && !v.startsWith("?") ? "?"+v : v;
    },
    get query() { return params; }, set query(v) { query(pairs(v)); },
    get headers() { return headers; }, set headers(v) { data.headers = pairs(v); },
    get cookies() { return cookies; }, set cookies(v) {
      const rows = pairs(v);
      headers.delete("cookie");
      for (const row of rows) cookies.append(...row);
    },
    get hasBodyAccess() { return data.bytes !== null; },
    get bytes() { return bytes().slice(); }, set bytes(v) {
      bytes();
      if (!Array.isArray(v) && !(v instanceof Uint8Array)) throw TypeError();
      body = data.bytes = Array.from(v);
    },
    get text() { return text(); }, set text(v) { setText(v); },
    get json() { return JSON.parse(text()); },
    set json(v) { setText(JSON.stringify(v), "application/json"); },
    get form() { return form; },
    set form(v) { setText(join(pairs(v)), "application/x-www-form-urlencoded"); }
  });
  if (run(request) !== undefined) throw TypeError();
  return JSON.stringify({method:request.method,url:request.url,headers:data.headers,body});
}
