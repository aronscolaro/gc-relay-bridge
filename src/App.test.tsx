import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import App from "./App";

describe("App shell", () => {
  it("starts in the safe disarmed dashboard state", async () => {
    render(<App />);

    expect(await screen.findByRole("button", { name: "DISARMED" })).toBeInTheDocument();
    expect(screen.getByAltText("NOVA XD")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
    expect(screen.getByText("Relay 1 — Work lights")).toBeInTheDocument();
  });

  it("uses an in-app confirmation to enter commissioning and exposes manual tests", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "COMMISSIONING" }));
    expect(screen.getByRole("heading", { name: "Enter Commissioning" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "COMMISSIONING" })).toHaveAttribute(
        "aria-pressed",
        "true",
      );
    });
    expect(screen.getAllByRole("button", { name: "Test On" }).length).toBeGreaterThan(0);
  });

  it("opens the Art-Net monitor and renders all 512 channels", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "Art-Net" }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Channel 512, value 0" })).toBeInTheDocument();
    });
    expect(screen.getByRole("button", { name: "Channel 128, value 204" })).toBeInTheDocument();
  });

  it("tests a Global Caché endpoint without exposing an actuation action", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "Global Caché" }));
    const testConnection = screen.getByRole("button", { name: "Test connection and capabilities" });
    expect(testConnection).toBeDisabled();
    fireEvent.change(screen.getByLabelText("IPv4 address or hostname"), {
      target: { value: "192.0.2.70" },
    });
    fireEvent.click(testConnection);

    expect(await screen.findByText("Browser preview · simulated data")).toBeInTheDocument();
    expect(screen.getByText("3 relays")).toBeInTheDocument();
    expect(screen.getByText("Module 1 · Relay 3")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /turn (on|off)|test (on|off)|force (on|off)/i }),
    ).not.toBeInTheDocument();
  });

  it("runs MIDI Learn with an explicit candidate confirmation", async () => {
    render(<App />);
    await screen.findByRole("heading", { name: "Dashboard" });

    fireEvent.click(screen.getByRole("button", { name: "MIDI" }));
    fireEvent.click(await screen.findByRole("button", { name: "Connect input" }));
    fireEvent.click(await screen.findByRole("button", { name: "Start Learn · 15 s" }));

    expect(await screen.findByText("Waiting for MIDI input")).toBeInTheDocument();
    expect(await screen.findByText("Candidate captured · event not forwarded")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Confirm control" }));
    expect(await screen.findByText("Control confirmed")).toBeInTheDocument();
  });
});
