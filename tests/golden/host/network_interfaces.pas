// puy-test: native-only, test-net=native
program NetworkInterfaces;

// The interfaces of the machine that runs the case: only what every machine has is shown.
uses
  System.SysUtils, Puy.Net.Sockets, Puy.Tasks;

function HasLoopback(const Interfaces: TArray<TNetworkInterface>): Boolean;
begin
  for var Item in Interfaces do
    if Item.IsLoopback and Item.IsUp then
      for var Entry in Item.Addresses do
        if (Entry.Address = TIPAddress.Loopback) and (Entry.PrefixLength = 8) then
          Exit(True);
  Result := False;
end;

begin
  var Interfaces := TNetworkInterface.All;
  WriteLn('127.0.0.1/8 on a loopback that is up: ', HasLoopback(Interfaces));

  // In the order of the indexes, each of them once; what is wrong is shown.
  var Previous := 0;
  for var Item in Interfaces do
  begin
    if (Item.Name = '') or (Item.Index <= Previous) then
      WriteLn('wrong: ', Item.Index, ' ', Item.Name, ' after ', Previous);
    Previous := Item.Index;
    for var Entry in Item.Addresses do
      if (Entry.PrefixLength < 0) or (Entry.PrefixLength > Length(Entry.Address.GetBytes) * 8) then
        WriteLn('wrong: ', Item.Name, ' ', Entry.Address.ToString, '/', Entry.PrefixLength);
  end;

  // With another task the list is made on a thread of the pool.
  var Other := TTask.Future<Boolean>(
    function: Boolean
    begin
      Result := HasLoopback(TNetworkInterface.All);
    end
  );
  WriteLn('beside another task: ', HasLoopback(TNetworkInterface.All), ' ', Other.Value);
end.
