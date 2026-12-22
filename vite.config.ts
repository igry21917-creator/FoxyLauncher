import { defineConfig } from "vite";
export default defineConfig({
  clearScreen: false,
  server: { host: "127.0.0.1", port: 1420, strictPort: true },
  build: {
    rolldownOptions: {
      output: {
        codeSplitting: {
          includeDependenciesRecursively: false,
          groups: [
            { name: "three-core", test: /\/three\/build\/three\.core\.js$/, priority: 1 },
            { name: "three", test: /\/three\// },
          ],
        },
      },
    },
  },
});
