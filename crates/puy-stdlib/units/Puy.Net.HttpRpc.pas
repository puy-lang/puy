unit Puy.Net.HttpRpc;

// Requests and responses of Puy.IO.Rpc over stateless HTTP: TRpcHttpServer answers the requests
// and notifications that clients POST as envelopes, with one table of handlers for all of them,
// and keeps a queue of events per client that the clients take with rpc.poll; TRpcHttpClient
// sends them and polls. See docs/spec/stdlib/Puy.IO.Rpc/Http.md.

interface

uses
  Puy.IO.Rpc,
  Puy.Isolates,
  Puy.Net.Http,
  Puy.Net.HttpClient,
  Puy.Net.HttpServer,
  System.Generics.Collections,
  System.SysUtils;

{$I Puy.Net.HttpRpc/TRpcHttpServer.Interface.inc}
{$I Puy.Net.HttpRpc/TRpcHttpClient.Interface.inc}

implementation

uses
  Puy.Cbor,
  Puy.Platform,
  Puy.Serialization,
  Puy.Tasks,
  System.Classes;

{$I Puy.Net.HttpRpc/TRpcHttpServer.Implementation.inc}
{$I Puy.Net.HttpRpc/TRpcHttpClient.Implementation.inc}

end.
