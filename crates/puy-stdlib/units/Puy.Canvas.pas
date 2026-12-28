unit Puy.Canvas;

// Drawing in two dimensions (docs/spec/stdlib/Puy.Canvas/README.md): what a program draws with
// (TCanvas), and what a place to draw on does (TCanvasBackend). The names follow the canvas of
// HTML.

interface

uses
  Puy.Imaging,
  System.SysUtils;

{$I Puy.Canvas/CanvasTypes.Interface.inc}
{$I Puy.Canvas/TPath2D.Interface.inc}
{$I Puy.Canvas/TCanvas.Interface.inc}

implementation

uses
  System.Math;

{$I Puy.Canvas/CanvasTypes.Implementation.inc}
{$I Puy.Canvas/TPath2D.Implementation.inc}
{$I Puy.Canvas/TCanvas.Implementation.inc}

end.
