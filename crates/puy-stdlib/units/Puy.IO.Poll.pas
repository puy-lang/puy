unit Puy.IO.Poll;

// Waiting for any of several sockets and pipes to become ready.
// See docs/spec/stdlib/Puy.IO.Poll/README.md.

interface

uses
  Puy.IO,
  Puy.IO.Native,
  Puy.Platform,
  System.SysUtils;

type
  TPollReady = record
    Item: IPollable;
    Events: TPollEvents;
    Tag: Integer;
  end;

  TPoll = class(TRefObject)
  private
    type
      TEntry = record
        Item: IPollable;
        Events: TPollEvents;
        Tag: Integer;
        Source: TPollSource;
      end;
    var
      FBackend: TIOBackend;
      FSet: TPollSet;
      FEntries: TArray<TEntry>;
    function IndexOf(const Item: IPollable): Integer;
    procedure Delete(Index: Integer);
    procedure RemoveClosed;
    function GetCount: Integer;
  public
    constructor Create(Backend: TIOBackend = TIOBackend.Auto);
    procedure Add(const Item: IPollable; Events: TPollEvents; Tag: Integer = 0);
    procedure Modify(const Item: IPollable; Events: TPollEvents);
    procedure Remove(const Item: IPollable);
    function Wait(Timeout: Integer = -1): TArray<TPollReady>;
    property Backend: TIOBackend read FBackend;
    property Count: Integer read GetCount;
  end;

implementation

uses
  Puy.Tasks;

// The events as the mask of TPollSet: bit 0 for Read, bit 1 for Write.
function EventMask(Events: TPollEvents): Integer;
begin
  Result := 0;
  if TPollEvent.Read in Events then
    Result := Result or 1;
  if TPollEvent.Write in Events then
    Result := Result or 2;
end;

function MaskEvents(Mask: Integer): TPollEvents;
begin
  Result := [];
  if Mask and 1 <> 0 then
    Include(Result, TPollEvent.Read);
  if Mask and 2 <> 0 then
    Include(Result, TPollEvent.Write);
end;

constructor TPoll.Create(Backend: TIOBackend);
begin
  inherited Create;
  if Backend = TIOBackend.Unavailable then
    raise EArgumentException.Create('TPoll.Create: Unavailable is not a backend');
  FBackend := TCapabilities.IOBackend;
  FSet := TPollSet.Create;
  // Another backend than the runtime's waits with sets of its own (design/net.md 9.3).
  if (Backend <> TIOBackend.Auto) and (Backend <> FBackend) then
  begin
    FSet.UseBackend(Ord(Backend));
    FBackend := Backend;
  end;
end;

function TPoll.IndexOf(const Item: IPollable): Integer;
begin
  for var I := 0 to High(FEntries) do
    if FEntries[I].Item = Item then
      Exit(I);
  Result := -1;
end;

procedure TPoll.Delete(Index: Integer);
begin
  FSet.Remove(Index);
  // A new array: a Wait in progress keeps the entries it waits on.
  FEntries := Copy(FEntries, 0, Index) + Copy(FEntries, Index + 1, Length(FEntries));
end;

procedure TPoll.RemoveClosed;
begin
  for var I := High(FEntries) downto 0 do
    if FEntries[I].Source.Closed then
      Delete(I);
end;

function TPoll.GetCount: Integer;
begin
  RemoveClosed;
  Result := Length(FEntries);
end;

procedure TPoll.Add(const Item: IPollable; Events: TPollEvents; Tag: Integer);
begin
  if Item = nil then
    raise EArgumentNilException.Create('TPoll.Add: the item is nil');
  RemoveClosed;
  if IndexOf(Item) >= 0 then
    raise EInOutError.Create('TPoll.Add: the item is already registered');
  var Entry := Default(TEntry);
  Entry.Item := Item;
  Entry.Events := Events;
  Entry.Tag := Tag;
  Entry.Source := Item.PollSource;
  FSet.Add(Entry.Source, EventMask(Events));
  FEntries := FEntries + [Entry];
end;

procedure TPoll.Modify(const Item: IPollable; Events: TPollEvents);
begin
  RemoveClosed;
  var Index := IndexOf(Item);
  if Index < 0 then
    raise EInOutError.Create('TPoll.Modify: the item is not registered');
  FSet.Modify(Index, EventMask(Events));
  FEntries := Copy(FEntries);
  FEntries[Index].Events := Events;
end;

procedure TPoll.Remove(const Item: IPollable);
begin
  RemoveClosed;
  var Index := IndexOf(Item);
  if Index < 0 then
    raise EInOutError.Create('TPoll.Remove: the item is not registered');
  Delete(Index);
end;

function TPoll.Wait(Timeout: Integer): TArray<TPollReady>;
begin
  if Timeout < -1 then
    raise EArgumentOutOfRangeException.Create('TPoll.Wait: the timeout must be -1 or more');
  RemoveClosed;
  // The entries as the set has them now; another task may change the set while this waits.
  var Entries := FEntries;
  // What a stream holds already is ready without asking the OS.
  var Pending: TArray<TPollEvents>;
  SetLength(Pending, Length(Entries));
  var AnyPending := False;
  var AnyEvents := False;
  for var I := 0 to High(Entries) do
    if Entries[I].Events <> [] then
      AnyEvents := True;
  // Nothing could ever become ready.
  if not AnyEvents then
    Exit(nil);
  for var I := 0 to High(Entries) do
  begin
    Pending[I] := Entries[I].Item.PollPending(Entries[I].Events) * Entries[I].Events;
    if Pending[I] <> [] then
      AnyPending := True;
  end;

  var Masks: TArray<Integer>;
  var PollSet := FSet;
  if AnyPending or (Timeout = 0) then
    Masks := PollSet.Wait(False)
  else if Timeout = -1 then
    Masks := PollSet.Wait(True)
  else
    try
      Masks := TTask.WithTimeout<TArray<Integer>>(
        Cardinal(Timeout),
        function: TArray<Integer>
        begin
          Result := PollSet.Wait(True);
        end
      );
    except
      on ETimeoutError do
        Masks := nil;
    end;

  Result := nil;
  for var I := 0 to High(Entries) do
  begin
    var Events := Pending[I];
    if I < Length(Masks) then
      Events := Events + MaskEvents(Masks[I]);
    if Events <> [] then
    begin
      var Ready := Default(TPollReady);
      Ready.Item := Entries[I].Item;
      Ready.Events := Events;
      Ready.Tag := Entries[I].Tag;
      Result := Result + [Ready];
    end;
  end;
end;

end.
