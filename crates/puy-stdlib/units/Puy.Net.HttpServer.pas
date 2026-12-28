unit Puy.Net.HttpServer;

// A small HTTP/1.1 server: one function takes a request and returns the response; each
// connection runs in its own task. THttpFileHandler serves the files under a directory.

interface

uses
  Puy.IO,
  Puy.Net.EventStream,
  Puy.Net.Http,
  Puy.Net.Sockets,
  Puy.Net.Tls,
  Puy.Random,
  System.Classes,
  System.SysUtils;

{$I Puy.Net.HttpServer/HttpServerMessages.Interface.inc}
{$I Puy.Net.HttpServer/THttpServer.Interface.inc}
{$I Puy.Net.HttpServer/THttpFileHandler.Interface.inc}

implementation

uses
  Puy.Isolates,
  Puy.Logging,
  Puy.Net.Http.Native,
  Puy.Net.HttpServer.Native,
  Puy.Platform,
  Puy.Resources,
  Puy.Signals,
  Puy.Tasks,
  System.Diagnostics,
  System.Generics.Collections,
  System.IOUtils,
  System.Math,
  System.StrUtils;

{$I Puy.Net.HttpServer/HttpServerMessages.Implementation.inc}
{$I Puy.Net.HttpServer/THttpServer.Implementation.inc}
{$I Puy.Net.HttpServer/THttpFileHandler.Implementation.inc}

end.
