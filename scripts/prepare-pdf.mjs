import { cp, mkdir } from "node:fs/promises";

const destination = new URL("../public/pdfjs/", import.meta.url);
await mkdir(destination, { recursive: true });
for (const name of ["cmaps", "standard_fonts", "iccs", "wasm", "LICENSE"]) {
  await cp(new URL(`../node_modules/pdfjs-dist/${name}`, import.meta.url), new URL(name, destination), {
    recursive: true,
  });
}

const notices = new URL("../public/notices/", import.meta.url);
await mkdir(notices, { recursive: true });
for (const name of ["react", "react-dom", "lucide-react"]) {
  const safeName = name.replace("/", "-");
  await cp(new URL(`../node_modules/${name}/LICENSE`, import.meta.url), new URL(`${safeName}.txt`, notices));
}
for (const name of ["MIT", "APACHE-2.0"]) {
  await cp(new URL(`../node_modules/@tauri-apps/api/LICENSE-${name}`, import.meta.url), new URL(`tauri-api-${name}.txt`, notices));
}
