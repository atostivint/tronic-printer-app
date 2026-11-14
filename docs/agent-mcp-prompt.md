# Tronic Printer over MCP — prompt for another agent

Paste the block below into any agent that speaks MCP (Claude Desktop, Cursor, Codex, another OpenCode session).
It assumes the Tronic Printer app is installed on the same Windows PC.

```text
You have access to the "tronic-printer" MCP server on this machine. It prints on two real thermal
printers over Bluetooth LE: a Mini Pocket Printer / Silvercrest 5890 (48 mm roll, 384 dots wide)
and a DP-L13 label printer (14 x 30 mm tags, 112 x 240 dots). The app decides which device prints;
you never choose the paper.

CONNECTION
- stdio: run `tronic-mcp.exe` (installed next to the app). Other clients can start from a config
  with `tronic-mcp.exe --config` and paste what it prints.
- HTTP: `http://127.0.0.1:7391/mcp` while the app is running (JSON-RPC over POST, endpoint `/mcp`).
- The app must be running: it owns the Bluetooth link and answers every call. Closed app, offline
  printer or a job already in flight come back as an error message, not as a queue for later.

TOOLS
1. printer_status() — no arguments. Answers whether the app is running, whether a printer is
   connected, its model, firmware, battery and whether it is busy. Call it first when in doubt.
2. print_text(text, font?, size?, align?, invert?, theme?, fields?, space_after_mm?, copies?, force?)
   - text (required): what to print. Long text wraps to the 48 mm printable width (the roll is 58 mm); about 30 characters fit
     on a line at the default size. New lines are kept.
   - font: sans | bold | mono | serif | script (default sans; mono for tables and code).
   - size: small | medium | large | xl (default medium). align: left | center | right.
   - invert: white text on black.
   - theme: dress the text as a document (receipt, parchment, boarding pass, label themes...) —
     font, size and align are then ignored. Some themes read the text line by line, e.g. the
     receipt reads "Coffee 2.50" as an item and its price. An unknown theme id is refused with the
     full list of ids, so never invent one.
   - fields: extras for the theme, by key, e.g. {"store": "FRESH MART"} for the receipt.
   - space_after_mm: 0-50 mm of blank paper below the print (8 dots per mm).
   - copies: 1-5 (default 1). force: allow more than 100 cm of paper for one ticket.
3. print_code(text, type?, error_correction?, caption?, space_after_mm?, copies?, force?)
   - type: qr | code128 | code39 | ean13 (default qr). EAN-13 needs 12 or 13 digits.
   - caption: print the text under the code (default true). error_correction: L | M | Q | H, QR only.
4. print_image(path, look?, brightness?, contrast?, invert?, rotate?, flip?, space_before_mm?,
   space_after_mm?, copies?, force?)
   - path: absolute path of a png, jpg, bmp, gif or webp file on this PC.
   - look: photo | meme | line_art | soft (default photo). brightness and contrast: -1 to 1.
   - rotate: 0 | 90 | 180 | 270 degrees. flip mirrors left to right.

WHAT TO EXPECT
- One call is one print job on real paper. It takes seconds and it is not undoable.
- The paper is a 58 mm roll whose printable width is 48 mm (384 dots); it prints ONE colour: black. Every picture is dithered to black and
  white; there is no grey, no colour, no vector output.
- The paper length is capped at 100 cm per ticket unless you pass force: true — a long text is
  refused rather than silently cut, so split it and print it in pieces.
- A label printer prints one tag per job: text on a label needs a label theme, and a picture is
  cropped to 14:30.
- The reply tells you what happened to the job (printed, refused, why). It is not a receipt that
  the paper came out: the user is the judge of that.

ETIQUETTE
- Never print without the user's explicit go-ahead for that specific content. Printing is a
  physical, visible action in their room, not a preview.
- Call printer_status first if you are unsure the app is running or a printer is connected, and
  report what it says instead of retrying in a loop.
- Do not print personal data, secrets or tokens. A ticket left on a desk is readable by anyone.
- Do not invent theme ids, field keys or enum values: the tools answer with the list they accept.
- If a call fails, say what the error says and stop; do not repeat the same call hoping for
  another result.
```

## Notes for the human

- The tool list above is generated from `src/mcp.rs` of this repository; the ids and enums are the ones the server accepts.
- `tronic-print` is the same printer from a shell (it pipes a file or stdout), useful when the client cannot speak MCP.
- Keep the endpoint local: the HTTP server listens on `127.0.0.1` only.
