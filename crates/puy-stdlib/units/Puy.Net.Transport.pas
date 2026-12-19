unit Puy.Net.Transport;

// Making and accepting connections from an address string: the dialers and listeners of TCP,
// Unix domain sockets, named pipes, TLS and WebSocket behind one interface.
// See docs/spec/stdlib/Puy.Net.Transport/README.md.

interface

uses
  Puy.IO,
  Puy.IO.Pipes,
  Puy.Net.Sockets,
  Puy.Net.Tls,
  Puy.Net.WebSocket,
  System.SysUtils;

type
  IStreamDialer = Puy.IO.IStreamDialer;
  IStreamListener = Puy.IO.IStreamListener;

{$I Puy.Net.Transport/TTransport.Interface.inc}

implementation

uses
  Puy.Net.Http,
  Puy.Net.HttpClient;

{$I Puy.Net.Transport/TTransport.Implementation.inc}

end.
