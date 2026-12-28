type
  // How a new pixel is made of the old ones when the size changes
  TResampling = (
    // The nearest pixel as it is: no new colors
    Nearest,
    // Between the neighbors when enlarging, a weighted average when reducing
    Linear,
    // Sharper than Linear, and slower
    Lanczos3
  );
