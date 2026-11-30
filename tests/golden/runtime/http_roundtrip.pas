program http_roundtrip;

// Fixed and chunked requests and responses round trip over one byte stream in order.
uses System.SysUtils, System.Classes, Puy.Net.Http;

procedure Show(const Body: TStream);
begin
  var Bytes: TBytes;
  SetLength(Bytes, 2);
  Write('[');
  var N := Body.Read(Bytes, 2);
  while N > 0 do
  begin
    Write(TEncoding.UTF8.GetString(Bytes, 0, N));
    N := Body.Read(Bytes, 2);
  end;
  WriteLn(']');
  Body.Close;
end;

begin
  var S := TBytesStream.Create;
  var W := THttpWriter.Create(S);
  var Req := THttpRequestHead.Create;
  Req.Method := 'POST';
  Req.Headers.Add('Host', 'example.test');
  Req.Target := '/fixed';
  var B := W.WriteRequestHead(Req, 3);
  B.WriteText('abc');
  B.Close;
  Req.Target := '/chunked';
  B := W.WriteRequestHead(Req, -1);
  B.WriteText('de');
  B.WriteText('f');
  B.Close;
  var Res := THttpResponseHead.Create;
  Res.StatusCode := THttpStatus.Created;
  B := W.WriteResponseHead(Res, 2, 'POST');
  B.WriteText('xy');
  B.Close;
  Res.StatusCode := THttpStatus.OK;
  B := W.WriteResponseHead(Res, -1, 'POST');
  B.WriteText('z');
  B.Close;
  S.Position := 0;
  var R := THttpReader.Create(S, THttpLimits.ServerDefault);
  for var I := 1 to 2 do
  begin
    Req := R.ReadRequestHead;
    WriteLn(Req.Method, ' ', Req.Target, ' ', Req.Headers.Value('Host'));
    Show(R.OpenRequestBody(Req));
  end;
  for var I := 1 to 2 do
  begin
    Res := R.ReadResponseHead;
    WriteLn(Res.StatusCode, ' ', Res.ReasonPhrase);
    Show(R.OpenResponseBody(Res, 'POST'));
  end;
  WriteLn(R.ReadResponseHead = nil);
end.
