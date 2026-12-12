// Reserved words and the directives the parser reads as such are written in lowercase; the same
// words read as identifiers keep their spelling.
unit Shapes;

interface

type
  TShape = class(TObject)
  strict private
    FName: string;
    FRead: Integer;
  public
    procedure Draw; virtual; abstract;
    function Area: Double; virtual;
    procedure Read(out Value: Integer); overload;
    property Name: string read FName write FName;
    property Index: Integer read FRead;
  end;

  TSquare = class sealed(TShape)
  public
    procedure Draw; override;
  end;

implementation

procedure TSquare.Draw;
var
  &Begin: Integer;
begin
  &Begin := 1;
  if (&Begin > 0) and not (&Begin mod 2 = 0) then
    Read(&Begin)
  else
    Name := nil;
end;

end.
