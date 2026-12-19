unit Puy.Net.WebSocket;

// WebSocket (RFC 6455): the client's opening handshake (Connect), the server's (Accept, an answer
// of Puy.Net.HttpServer), and messages over a stream
// whose opening handshake is done: frames, fragments, control frames and the closing handshake.
// A WebSocket also serves as a message connection (Puy.IO.Messages) and as a TIOStream
// (TWebSocketStream), which TWebSocketDialer and TWebSocketListener make for Puy.Net.Transport.
// Where the host has a WebSocket client of its own (the browser's), a client connects through it
// (README.md 12). See docs/spec/stdlib/Puy.Net.WebSocket/README.md.

interface

uses
  Puy.IO,
  Puy.IO.Messages,
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  Puy.Net.Sockets,
  Puy.Net.Tls,
  // The Rust part of the unit; its connection of the browser's WebSocket is a field of TWebSocket
  Puy.Net.WebSocket.Native,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.WebSocket/WebSocketTypes.Interface.inc}
{$I Puy.Net.WebSocket/TWebSocket.Interface.inc}
{$I Puy.Net.WebSocket/TWebSocketStream.Interface.inc}

implementation

uses
  Puy.Crypto,
  Puy.Net.Http.Internal,
  Puy.Platform,
  System.Diagnostics,
  System.Hash,
  System.Math,
  System.NetEncoding;

{$I Puy.Net.WebSocket/WebSocketTypes.Implementation.inc}
{$I Puy.Net.WebSocket/TWebSocket.Implementation.inc}
{$I Puy.Net.WebSocket/TWebSocketStream.Implementation.inc}

end.
