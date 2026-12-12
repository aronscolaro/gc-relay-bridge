import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import App from "./App";

describe("App shell", () => {
  it("starts in the safe disarmed dashboard state", async () => {
    render(<App />);

    expect(await screen.findByRole("button", { name: "DESARMADO" })).toBeInTheDocument();
    expect(screen.getByAltText("NOVA XD")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
    expect(screen.getByText("Relé 1 — Luz técnica")).toBeInTheDocument();
  });

  it("uses an in-app confirmation to enter commissioning and exposes manual tests", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "COMISSIONAMENTO" }));
    expect(screen.getByRole("heading", { name: "Entrar em Comissionamento" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Confirmar" }));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "COMISSIONAMENTO" })).toHaveAttribute(
        "aria-pressed",
        "true",
      );
    });
    expect(screen.getAllByRole("button", { name: "Testar On" }).length).toBeGreaterThan(0);
  });

  it("opens the Art-Net monitor and renders all 512 channels", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "Art-Net" }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Canal 512, valor 0" })).toBeInTheDocument();
    });
    expect(screen.getByRole("button", { name: "Canal 128, valor 204" })).toBeInTheDocument();
  });

  it("tests a Global Caché endpoint without exposing an actuation action", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "Global Caché" }));
    const testConnection = screen.getByRole("button", { name: "Testar conexão e capacidades" });
    expect(testConnection).toBeDisabled();
    fireEvent.change(screen.getByLabelText("IPv4 ou hostname"), {
      target: { value: "192.0.2.70" },
    });
    fireEvent.click(testConnection);

    expect(await screen.findByText("Prévia do navegador · dados simulados")).toBeInTheDocument();
    expect(screen.getByText("3 relés")).toBeInTheDocument();
    expect(screen.getByText("Módulo 1 · Relé 3")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /ligar|desligar/i })).not.toBeInTheDocument();
  });

  it("runs MIDI Learn with an explicit candidate confirmation", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "MIDI" }));
    fireEvent.click(await screen.findByRole("button", { name: "Conectar entrada" }));
    fireEvent.click(await screen.findByRole("button", { name: "Iniciar Learn · 15 s" }));

    expect(await screen.findByText("Aguardando controle MIDI")).toBeInTheDocument();
    expect(
      await screen.findByText("Candidato capturado · evento não encaminhado"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Confirmar controle" }));
    expect(await screen.findByText("Controle confirmado")).toBeInTheDocument();
  });
});
