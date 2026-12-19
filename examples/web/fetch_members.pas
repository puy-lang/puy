program FetchMembers;

// THTTPClient in the browser (docs/guide/web.md): asks chat_server.pas who is in its room, over
// the browser's fetch, and reads the JSON answer. Build it with
// `puy build --target web fetch_members.pas` and open the page from the chat server (`--root`),
// or pass the server's URL as the first argument (the "args" of the page's options).
//
// The same code runs natively too. In the browser, a server of another origin answers only if it
// allows the page's origin (CORS; chat_server.pas --allow-origin), and fetch does not tell why it
// failed.

uses
  Puy.Net.HttpClient,
  System.JSON,
  System.SysUtils;

begin
  var Base := 'http://127.0.0.1:8080';
  if ParamCount >= 1 then
    Base := ParamStr(1);
  var Client := THTTPClient.Create;
  try
    var Response := Client.Get(Base + '/api/members');
    if Response.StatusCode <> 200 then
    begin
      WriteLn('the server answered ', Response.StatusCode, ' ', Response.StatusText);
      ExitCode := 1;
      Exit;
    end;
    var Answer := TJSONObject.ParseJSONValue(Response.ContentAsString) as TJSONObject;
    var Members := Answer.GetValue<TJSONArray>('members');
    WriteLn('lines said: ', Answer.GetValue<Integer>('lines'));
    if Members.Count = 0 then
      WriteLn('nobody is in the room')
    else
      for var Member in Members do
        WriteLn('in the room: ', Member.Value);
  except
    // A refused connection, or (in the browser) a server that does not allow the page's origin
    on E: ENetHTTPClientException do
    begin
      WriteLn(ErrOutput, 'cannot ask ', Base, ': ', E.Message);
      ExitCode := 1;
    end;
  end;
end.
