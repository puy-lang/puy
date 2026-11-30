program http_write;

// The writer controls framing, formats the wire once per head or chunk, and guards incomplete bodies.
uses System.SysUtils, System.Classes, Puy.Net.Http;

type
  TCountingStream = class(TBytesStream)
  public
    Calls: Integer;
    FailOnCall: Integer;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TCountingStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Inc(Calls);
  if Calls = FailOnCall then
    raise EWriteError.Create('transport write failed');
  Result := inherited Write(Buffer, Offset, Count);
end;

procedure Show(const Stream: TCountingStream);
begin
  var Wire := TEncoding.UTF8.GetString(Stream.Bytes);
  WriteLn(Stream.Calls, ' writes [', StringReplace(StringReplace(Wire, #13, '\r', [TReplaceFlag.rfReplaceAll]),
    #10, '\n', [TReplaceFlag.rfReplaceAll]), ']');
  Stream.Size := 0;
  Stream.Position := 0;
  Stream.Calls := 0;
end;

procedure CheckTransportFailure(FailOnCall: Integer);
begin
  var Stream := TCountingStream.Create;
  Stream.FailOnCall := FailOnCall;
  var Writer := THttpWriter.Create(Stream);
  var Head := THttpResponseHead.Create;
  var Body: TStream := nil;
  try
    Body := Writer.WriteResponseHead(Head, -1, 'GET');
    Body.WriteText('a');
    Body.Close;
  except
    on E: EWriteError do WriteLn('first failure: ', E.ClassName, ': ', E.Message);
  end;
  if Body <> nil then
  begin
    try
      Body.WriteText('b');
    except
      on E: EStreamError do WriteLn('retry write: ', E.ClassName, ': ', E.Message);
    end;
    try
      Body.Close;
    except
      on E: EStreamError do WriteLn('retry close: ', E.ClassName, ': ', E.Message);
    end;
  end;
  try
    Writer.WriteResponseHead(Head, 0, 'GET');
  except
    on E: Exception do WriteLn('retry head: ', E.ClassName, ': ', E.Message);
  end;
  WriteLn('calls ', Stream.Calls);
end;

begin
  var Stream := TCountingStream.Create;
  var W := THttpWriter.Create(Stream);
  var Request := THttpRequestHead.Create;
  Request.Headers.Add('Host', 'example.test');
  Request.Headers.Add('x-text', 'café');
  Request.Headers.Add('CONTENT-LENGTH', 'bogus');
  Request.Headers.Add('transfer-encoding', 'bogus');
  W.WriteRequestHead(Request, 0).Close;
  Show(Stream);
  var MethodList: TArray<string> := ['POST', 'PUT', 'PATCH'];
  for var Method in MethodList do
  begin
    Request.Method := Method;
    W.WriteRequestHead(Request, 0).Close;
    Show(Stream);
  end;
  var Bytes := TEncoding.UTF8.GetBytes('123456789abcdef');
  var B := W.WriteRequestHead(Request, -1);
  B.Write(Bytes, 1, 0);
  B.Write(Bytes, Length(Bytes));
  B.Close;
  B.Close;
  Show(Stream);
  Request.Version := THttpVersion.Http10;
  for var I := 0 to 3 do
    try
      case I of
        0: W.WriteRequestHead(Request, -1);
        1: W.WriteRequestHead(Request, -2);
        2:
          begin
            Request.Method := 'GE T';
            W.WriteRequestHead(Request, 0);
          end;
        3:
          begin
            Request.Method := 'GET';
            Request.Target := '/a b';
            W.WriteRequestHead(Request, 0);
          end;
      end;
    except
      on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
    end;
  Show(Stream);

  var Response := THttpResponseHead.Create;
  Response.Headers.Add('Content-Length', 'ignored');
  Response.Headers.Add('Transfer-Encoding', 'ignored');
  var CodeList: TArray<Integer> := [100, 204, 304, 299];
  for var Code in CodeList do
  begin
    Response.StatusCode := Code;
    var MessageBody := W.WriteResponseHead(Response, 4, 'GET');
    if Code = 299 then
      MessageBody.Write(Bytes, 4);
    MessageBody.Close;
    if Code = 304 then
      W.WriteResponseHead(Response, -1, 'GET').Close;
    Show(Stream);
  end;
  Response.StatusCode := 200;
  W.WriteResponseHead(Response, 4, 'HEAD').Close;
  W.WriteResponseHead(Response, -1, 'HEAD').Close;
  Show(Stream);
  W.WriteResponseHead(Response, 0, 'GET').Close;
  Show(Stream);
  B := W.WriteResponseHead(Response, -1, 'GET');
  B.WriteText('x');
  B.Close;
  Show(Stream);
  Response.Version := THttpVersion.Http10;
  B := W.WriteResponseHead(Response, -1, 'GET');
  B.WriteText('until close');
  B.Close;
  Show(Stream);

  for var I := 0 to 1 do
    try
      if I = 0 then
        Response.StatusCode := 600
      else
      begin
        Response.StatusCode := 200;
        Response.ReasonPhrase := 'bad' + #127;
      end;
      W.WriteResponseHead(Response, -1, 'GET');
    except
      on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
    end;
  Response.ReasonPhrase := '';
  B := W.WriteResponseHead(Response, 5, 'GET');
  B.Write(Bytes, 3);
  for var I := 0 to 5 do
    try
      case I of
        0: B.Write(Bytes, 3);
        1: B.Close;
        2: W.WriteResponseHead(Response, 0, 'GET');
        3: B.Read(Bytes, 1);
        4: B.Seek(0, TSeekOrigin.soBeginning);
        5:
          begin
            B.Write(Bytes, 3, 2);
            B.Close;
            B.Write(Bytes, 1);
          end;
      end;
    except
      on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
    end;
  Show(Stream);
  B := W.WriteResponseHead(Response, 5, 'HEAD');
  try
    B.Write(Bytes, 1);
  except
    on E: EStreamError do WriteLn(E.ClassName, ': ', E.Message);
  end;
  B.Close;
  Show(Stream);
  Response.Version := THttpVersion.Http11;
  B := W.WriteResponseHead(Response, -1, 'GET');
  B.WriteText('x');
  B := nil;
  Show(Stream);
  CheckTransportFailure(1);
  CheckTransportFailure(2);
  CheckTransportFailure(3);
end.
