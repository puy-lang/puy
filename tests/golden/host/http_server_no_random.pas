// puy-test: no-random
program HttpServerNoRandom;

// The server needs its own host-seeded TRandom at creation, even when configured
// to accept valid request IDs from headers.

uses
  System.SysUtils, Puy.Net.HttpServer;

function Handle(const Request: THttpServerRequest): THttpServerResponse;
begin
  Result := THttpServerResponse.Empty;
end;

begin
  var Options := THttpServerOptions.Default;
  Options.TrustRequestIdHeader := True;
  try
    THttpServer.Create(Handle, Options);
    WriteLn('server created');
  except
    on E: ENotSupportedException do
      WriteLn(E.ClassName, ': ', E.Message, ' ', E.ErrorKind);
  end;
end.
