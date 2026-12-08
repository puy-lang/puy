unit Puy.Net.HttpServer;

// A small HTTP/1.1 server: one function takes a request and returns the response; each
// connection runs in its own task. THttpFileHandler serves the files under a directory.

interface

uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Net.Tls, Puy.Net.Http, Puy.Random;

{$I Puy.Net.HttpServer/HttpServerMessages.Interface.inc}
{$I Puy.Net.HttpServer/THttpServer.Interface.inc}
{$I Puy.Net.HttpServer/THttpFileHandler.Interface.inc}

implementation

uses
  System.Math, System.StrUtils, System.Diagnostics, System.Generics.Collections, System.IOUtils,
  Puy.Platform, Puy.Isolates, Puy.Tasks, Puy.Signals, Puy.Logging, Puy.Net.Http.Native;

{$I Puy.Net.HttpServer/HttpServerMessages.Implementation.inc}
{$I Puy.Net.HttpServer/THttpServer.Implementation.inc}
{$I Puy.Net.HttpServer/THttpFileHandler.Implementation.inc}

end.
