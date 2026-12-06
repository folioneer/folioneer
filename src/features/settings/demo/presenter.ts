import type { DemoError } from "@/bindings";

/** DEM-011, DEM-019, DEM-019A — the message for a demo that did not open. */
export function presentDemoError(error: DemoError): string {
  switch (error.code) {
    case "NotAvailable":
      return "settings.demo.not_available";
    case "AlreadyOpen":
      return "settings.demo.already_open";
    case "NotOpen":
    case "Unreadable":
      return "settings.demo.unreadable";
  }
}
