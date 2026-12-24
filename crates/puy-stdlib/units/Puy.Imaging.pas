unit Puy.Imaging;

// Images as pixels: reading, writing and changing them (docs/spec/stdlib/Puy.Imaging/README.md).
// The API and the checks of the arguments are in Pascal, the work on every pixel in Rust
// (Puy.Imaging.Native).
//
// Split so that each format has files of its own. The types a method of TPixelImage names come
// before it; its methods are declared in TPixelImage.Interface.inc and written in the file of
// their format.

interface

uses
  System.Classes,
  System.SysUtils;

{$I Puy.Imaging/ImageTypes.Interface.inc}
{$I Puy.Imaging/ImageFiles.Interface.inc}
{$I Puy.Imaging/Png.Interface.inc}
{$I Puy.Imaging/JpegWrite.Interface.inc}
{$I Puy.Imaging/Resize.Interface.inc}
{$I Puy.Imaging/TPixelImage.Interface.inc}

implementation

uses
  Puy.Imaging.Native,
  System.IOUtils;

{$I Puy.Imaging/ImageTypes.Implementation.inc}
{$I Puy.Imaging/TPixelImage.Implementation.inc}
{$I Puy.Imaging/Png.Implementation.inc}
{$I Puy.Imaging/JpegRead.Implementation.inc}
{$I Puy.Imaging/JpegWrite.Implementation.inc}
{$I Puy.Imaging/Resize.Implementation.inc}
// After the formats, whose functions it calls
{$I Puy.Imaging/ImageFiles.Implementation.inc}

end.
