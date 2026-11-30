program http_status_limits;

// Status constants, default limits and constructor diagnostics stay stable.
uses System.SysUtils, System.Classes, Puy.Net.Http;

procedure Show(const L: THttpLimits);
begin
  WriteLn(L.MaxStartLine, ' ', L.MaxHeaderLine, ' ', L.MaxHeaderBytes, ' ', L.MaxHeaderCount, ' ',
    L.MaxChunkLine, ' ', L.MaxBodySize);
end;

begin
  var Codes: TArray<Integer> := [100,
    THttpStatus.SwitchingProtocols, THttpStatus.OK, THttpStatus.Created,
    THttpStatus.Accepted, THttpStatus.NoContent, THttpStatus.PartialContent,
    THttpStatus.MovedPermanently, THttpStatus.Found, THttpStatus.SeeOther,
    THttpStatus.NotModified, THttpStatus.TemporaryRedirect, THttpStatus.PermanentRedirect,
    THttpStatus.BadRequest, THttpStatus.Unauthorized, THttpStatus.Forbidden,
    THttpStatus.NotFound, THttpStatus.MethodNotAllowed, THttpStatus.RequestTimeout,
    THttpStatus.Conflict, THttpStatus.Gone, THttpStatus.LengthRequired,
    THttpStatus.ContentTooLarge, THttpStatus.URITooLong, THttpStatus.UnsupportedMediaType,
    THttpStatus.RangeNotSatisfiable, THttpStatus.ExpectationFailed, THttpStatus.TooManyRequests,
    THttpStatus.RequestHeaderFieldsTooLarge, THttpStatus.InternalServerError, THttpStatus.NotImplemented,
    THttpStatus.BadGateway, THttpStatus.ServiceUnavailable, THttpStatus.GatewayTimeout,
    THttpStatus.HTTPVersionNotSupported, 299];
  for var Code in Codes do
    WriteLn(Code, ' [', THttpStatus.ReasonPhrase(Code), ']');
  Show(THttpLimits.ServerDefault);
  Show(THttpLimits.ClientDefault);
  for var I := 0 to 5 do
  begin
    var L := THttpLimits.ServerDefault;
    case I of
      0: L := Default(THttpLimits);
      1: L.MaxHeaderLine := 0;
      2: L.MaxHeaderBytes := -1;
      3: L.MaxHeaderCount := 0;
      4: L.MaxChunkLine := 0;
      5: L.MaxBodySize := -2;
    end;
    try
      THttpReader.Create(TBytesStream.Create, L);
    except
      on E: EArgumentOutOfRangeException do WriteLn(E.ClassName, ': ', E.Message);
    end;
  end;
  var E := EHttpProtocolError.Create('sample');
  WriteLn(E.StatusCode, ' ', Ord(E.ErrorKind = TIOErrorKind.ekOther), ' ', E.ErrorCode);
end.
