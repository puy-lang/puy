program http_list_items;

// THttpHeaders.ListItems splits every value of a name at commas, trims the elements and drops
// the empty ones; IsHttpToken tells the RFC 9110 tokens (the names WebSocket subprotocols use).
uses System.SysUtils, Puy.Net.Http;

procedure Show(const Items: TArray<string>);
begin
  Write(Length(Items), ':');
  for var Item in Items do
    Write(' [', Item, ']');
  WriteLn;
end;

begin
  var H := THttpHeaders.Create;
  H.Add('Connection', 'keep-alive, Upgrade');
  H.Add('X-Other', 'a, b');
  H.Add('connection', ' ,  close ,,'#9'x'#9);
  Show(H.ListItems('CONNECTION'));
  Show(H.ListItems('X-Other'));
  Show(H.ListItems('Missing'));
  H.Add('Empty', '');
  Show(H.ListItems('Empty'));
  try
    H.ListItems('bad name');
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  var Names: TArray<string> := ['chat', 'v1.chat', 'a!#$%&''*+-.^_`|~9', '', 'a b', 'a,b', 'a/b', 'é'];
  for var Name in Names do
    WriteLn('[', Name, '] ', IsHttpToken(Name));
end.
