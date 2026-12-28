program RefcountFreeNoFix;

uses System.Classes;

// The `Free` of what cannot be assigned has no fix; `puy fix` leaves the one of a property (its
// setter would run) and one with a comment inside as a suggestion (objects.md 3.2).

type
  TOwner = class
  private
    FStream: TMemoryStream;
    procedure SetStream(S: TMemoryStream);
  public
    property Inner: TMemoryStream read FStream;
    property Stream: TMemoryStream read FStream write FStream;
    property Checked: TMemoryStream read FStream write SetStream;
  end;

procedure TOwner.SetStream(S: TMemoryStream);
begin
  FStream := S;
end;

procedure P(const S: TMemoryStream; O: TOwner; List: TArray<TMemoryStream>);

  procedure Nested;
  begin
    S.Free;
  end;

begin
  Nested;
  S.Free;
  O.Inner.Free;
  O.Stream.Free;
  O.Checked.Free;
  for var X in List do
    X.Free;
  List[0]. { all of them } Free;
  var L := TMemoryStream.Create;
  L. { the last one } Free;
end;

begin
  P(nil, nil, nil);
end.
