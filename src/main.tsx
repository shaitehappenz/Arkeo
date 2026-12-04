import React from "react";
import ReactDOM from "react-dom/client";
import { BrowserRouter } from "react-router-dom";
import App from "./App";
import { AuthProvider } from "./lib/auth-context";
import { ConnectivityProvider } from "./lib/connectivity";
import { UpdaterProvider } from "./lib/updater";
import { Toaster } from "./components/ui/toaster";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <BrowserRouter>
      <ConnectivityProvider>
        <UpdaterProvider>
          <AuthProvider>
            <App />
            <Toaster />
          </AuthProvider>
        </UpdaterProvider>
      </ConnectivityProvider>
    </BrowserRouter>
  </React.StrictMode>,
);
