/* GPUI 0.3's libgpui.a is a manifest-only resource object. The MinGW
   startup manifest and GPUI both claim RT_MANIFEST 1. Keep LawKB's own
   combined manifest and icon, leaving all other input sections intact. */
SECTIONS {
    /DISCARD/ : {
        *default-manifest.o(.rsrc)
        *libgpui.a(.rsrc)
    }
} INSERT BEFORE .rsrc;
