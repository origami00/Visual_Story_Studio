import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

function Validation() {
  const [message, setMessage] = useState("Waiting for Rust…");

  useEffect(() => {
    async function verify() {
      const reply = await invoke<string>("ping");
      await invoke<void>("record_reply", { reply });
      setMessage(reply);
    }
    void verify().catch((error: unknown) => setMessage(`Validation failed: ${String(error)}`));
  }, []);

  return (
    <main>
      <h1>FND-005 Tauri validation</h1>
      <p role="status">{message}</p>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<Validation />);