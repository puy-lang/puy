unit Puy.Net.AuthTickets;

// Short-lived, single-use tickets that admit a connection (the WebSocket handshake, an SSE
// request): an identity and an expiry signed for one audience, checked without state but for a
// table of the nonces already used (docs/spec/stdlib/Puy.Net.AuthTickets/README.md). The
// signature is behind IAuthTicketSigner; the standard signers are HMAC-SHA2 and Ed25519.

interface

uses
  Puy.Crypto,
  Puy.Net.HttpServer,
  System.SysUtils;

{$I Puy.Net.AuthTickets/TAuthTicketSigners.Interface.inc}
{$I Puy.Net.AuthTickets/TAuthTickets.Interface.inc}

implementation

uses
  Puy.Logging,
  Puy.Net.Http,
  Puy.Net.Http.Internal,
  System.Generics.Collections,
  System.NetEncoding;

{$I Puy.Net.AuthTickets/TAuthTicketSigners.Implementation.inc}
{$I Puy.Net.AuthTickets/TAuthTickets.Implementation.inc}

end.
