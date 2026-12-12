// Reserved words and the directives the parser reads as such are written in lowercase; the same
// words read as identifiers keep their spelling.
UNIT Shapes;

INTERFACE

TYPE
  TShape = CLASS(TObject)
  STRICT PRIVATE
    FName: STRING;
    FRead: Integer;
  PUBLIC
    PROCEDURE Draw; VIRTUAL; ABSTRACT;
    FUNCTION Area: Double; Virtual;
    PROCEDURE Read(OUT Value: Integer); OVERLOAD;
    PROPERTY Name: STRING READ FName WRITE FName;
    PROPERTY Index: Integer Read FRead;
  END;

  TSquare = Class Sealed(TShape)
  Public
    Procedure Draw; Override;
  End;

Implementation

Procedure TSquare.Draw;
Var
  &Begin: Integer;
Begin
  &Begin := 1;
  If (&Begin > 0) And Not (&Begin Mod 2 = 0) Then
    Read(&Begin)
  Else
    Name := Nil;
End;

End.
