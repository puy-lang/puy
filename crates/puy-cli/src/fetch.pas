program PuyFetch;

// Fetches files over HTTP or HTTPS for the HTTP indexes of packages (docs/spec/packages.md 6.6).
// The CLI writes the requests on the standard input, four lines each, every line starting with
// `>` (so that none is empty): the URL, the file to write the body to, and the values of
// If-None-Match and If-Modified-Since (nothing after `>` for none). The command line would
// limit their number. The files are fetched at the
// same time, each in a task. The result is one line of JSON on the standard output: an array
// with one object per URL, in the order given:
//   {"status":200,"etag":"...","last_modified":"...","error":""}
// `status` is 0 when no response came, and `error` then says why. The body of a response other
// than 200 is not kept.

uses
  System.SysUtils, System.Classes, Puy.Tasks, Puy.Net.Http, Puy.Net.HttpClient;

type
  TResult = record
    Status: Integer;
    ETag: string;
    LastModified: string;
    Error: string;
  end;

// A JSON string: the quotes, the backslash and the control characters escaped.
function Quoted(const S: string): string;
begin
  Result := '"';
  for var C in S do
    if C = '"' then
      Result := Result + '\"'
    else if C = '\' then
      Result := Result + '\\'
    else if Ord(C) < 32 then
      Result := Result + '\u' + IntToHex(Ord(C), 4).ToLower
    else
      Result := Result + C;
  Result := Result + '"';
end;

function Fetch(const Client: THTTPClient; const URL, Dest, IfNoneMatch,
  IfModifiedSince: string): TResult;
begin
  Result := Default(TResult);
  var Headers := THttpHeaders.Create;
  if IfNoneMatch <> '' then
    Headers.Add('If-None-Match', IfNoneMatch);
  if IfModifiedSince <> '' then
    Headers.Add('If-Modified-Since', IfModifiedSince);
  try
    var Body: TStream := TFileStream.Create(Dest, fmCreate);
    var Response := Client.Get(URL, Body, Headers);
    Body := nil;
    Result.Status := Response.StatusCode;
    Result.ETag := Response.HeaderValue('ETag');
    Result.LastModified := Response.HeaderValue('Last-Modified');
  except
    on E: Exception do
    begin
      Result.Status := 0;
      Result.Error := E.Message;
    end;
  end;
end;

begin
  var Lines: TArray<string> := [];
  while not Eof do
  begin
    var S: string;
    ReadLn(S);
    Lines := Lines + [S.Substring(1)];
  end;
  var Count := Length(Lines) div 4;
  var Client := THTTPClient.Create;
  var Futures: TArray<IFuture<TResult>>;
  SetLength(Futures, Count);
  for var I := 0 to Count - 1 do
  begin
    var At := I * 4;
    var URL := Lines[At];
    var Dest := Lines[At + 1];
    var IfNoneMatch := Lines[At + 2];
    var IfModifiedSince := Lines[At + 3];
    Futures[I] := TTask.Future<TResult>(
      function: TResult
      begin
        Result := Fetch(Client, URL, Dest, IfNoneMatch, IfModifiedSince);
      end);
  end;
  var Line: string := '[';
  for var I := 0 to Count - 1 do
  begin
    var R := Futures[I].Value;
    if I > 0 then
      Line := Line + ',';
    Line := Line + '{"status":' + IntToStr(R.Status) + ',"etag":' + Quoted(R.ETag) +
      ',"last_modified":' + Quoted(R.LastModified) + ',"error":' + Quoted(R.Error) + '}';
  end;
  WriteLn(Line + ']');
end.
