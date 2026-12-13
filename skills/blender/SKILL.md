---
name: blender
description: "Blender modeling, sculpting, rigging, weight painting, animation, materials and FBX export to Unity or Unreal."
---

# Blender

Start with the requested asset, target engine, real dimensions and animation needs. Check the active object, mode and scene units. Preserve the original .blend and work on a duplicate for destructive edits. For procedural geometry use the blender-3d-modeling skill.

## Game asset workflow

1. Block out the silhouette at the intended scale. Check the pivot, forward direction and placement against the game camera.
2. Refine topology and UVs. Preview materials with the intended texture maps and check normals and the triangle budget.
3. For characters, test shoulder, elbow and knee bends in Pose Mode. Review a complete animation loop before baking clips.
4. Export only the asset and required rig. Import a known-size reference and check scale, facing direction, pivot, material slots and clip timing in the target project. Record the working preset.
5. Read the full guide below for shortcuts, modifiers and export details.

## Blender Interface and Workflows

### Workspace Layout
- **3D Viewport**: Main viewport for modeling and scene manipulation
- **Outliner**: Hierarchical view of scene objects
- **Properties Panel**: Object, modifier, and material properties
- **Timeline**: Animation timeline and playback controls
- **Graph Editor**: Animation curve editing
- **UV Editor**: UV mapping and texture editing
- **Shader Editor**: Node-based material and shader creation

### Navigation
- **Orbit**: Middle mouse button
- **Pan**: Shift + Middle mouse button
- **Zoom**: Scroll wheel
- **Numpad Views**: 1 (front), 3 (right), 7 (top), 5 (orthographic/perspective)
- **Frame Selected**: Period (.)
- **Frame All**: Home

### Object Modes
- **Object Mode**: Manipulate entire objects
- **Edit Mode**: Edit mesh geometry
- **Sculpt Mode**: Digital sculpting
- **Vertex Paint**: Paint vertex colors
- **Weight Paint**: Paint vertex weights for rigging
- **Texture Paint**: Paint textures directly on model
- **Pose Mode**: Animate rigged characters

## Modeling Tools and Techniques

### Primitives
- **Mesh Primitives**: Cube, Sphere, Cylinder, Cone, Torus, Plane, Monkey
- **Curve Primitives**: Bezier, NURBS curves
- **Surface Primitives**: NURBS surfaces
- **Metaballs**: Organic blobby shapes

### Edit Mode Tools
- **Extrude (E)**: Extrude faces, edges, or vertices
- **Inset (I)**: Create inset faces
- **Bevel (Ctrl+B)**: Bevel edges
- **Loop Cut (Ctrl+R)**: Add edge loops
- **Knife Tool (K)**: Cut custom geometry
- **Bridge Edge Loops**: Connect edge loops
- **Merge (M)**: Merge vertices
- **Dissolve (X)**: Remove geometry while maintaining shape

### Modifiers
- **Subdivision Surface**: Smooth subdivision
- **Mirror**: Mirror geometry across axis
- **Array**: Duplicate geometry in patterns
- **Boolean**: Combine, subtract, or intersect meshes
- **Decimate**: Reduce polygon count
- **Remesh**: Retopologize mesh
- **Shrinkwrap**: Project mesh onto target surface
- **Solidify**: Add thickness to surfaces

## Sculpting and Retopology

### Sculpt Mode
- **Brushes**: Draw, Clay Strips, Crease, Smooth, Inflate
- **Dyntopo**: Dynamic topology for sculpting
- **Multiresolution**: Subdivision sculpting
- **Masking**: Protect areas from sculpting
- **Falloff**: Control brush influence
- **Stroke Settings**: Spacing, jitter, smoothing

### Retopology
- **Shrinkwrap Modifier**: Project new topology onto sculpt
- **Snap to Face**: Snap vertices to surface
- **Poly Build**: Manual retopology tool
- **Bsurfaces**: Optional guided retopology tool
- **Quad Remesher**: Automatic quad-based retopology

## Blender Rigging and Weight Painting

### Armature
- **Bone Creation**: Add bones to create skeleton
- **Bone Editing**: Edit bone position, rotation, scale
- **Bone Layers**: Organize bones into layers
- **Bone Groups**: Group bones for organization
- **IK Constraints**: Inverse kinematics setup
- **Bone Collections**: Organize bones in Blender 4.0+

### Rigging Tools
- **Rigify**: Auto-rigging system for characters
- **Auto-Rig Pro**: Commercial rigging add-on
- **Human Meta-Rig**: Humanoid rig template
- **Constraints**: IK, Copy Rotation, Limit Rotation, etc.

### Weight Painting
- **Weight Paint Mode**: Paint vertex weights
- **Brush Settings**: Brush size, strength, falloff
- **Weight Tools**: Normalize, blur, smooth weights
- **Vertex Groups**: Assign vertices to bone groups
- **Mirror Weights**: Mirror weights across symmetry
- **Weight Gradient**: Create smooth weight transitions

## Grease Pencil and Animation Tools

### Grease Pencil
- **2D Drawing**: Draw 2D strokes in 3D space
- **Object Mode**: Manipulate grease pencil objects
- **Edit Mode**: Edit stroke points
- **Draw Mode**: Draw new strokes
- **Sculpt Mode**: Sculpt stroke thickness
- **Vertex Paint**: Paint stroke colors
- **Materials**: Assign materials to strokes

### Animation
- **Keyframing**: Insert keyframes (I)
- **Timeline**: Scrub and playback animation
- **Dope Sheet**: Overview of keyframes
- **Graph Editor**: Fine-tune animation curves
- **NLA Editor**: Non-linear animation editing
- **Action Editor**: Edit animation actions

## Blender to Unity/Unreal Export Pipelines

### Export Settings

Use File → Export → FBX and enable Selected Objects. Match the project's existing export and import settings. Avoid applying transforms to an animated rig or moving an intentional origin. For a static mesh, apply rotation and scale to a duplicate if required by the pipeline.

### Unity and Unreal

Use a one-metre reference and a visible forward marker. For Unity check for one world unit and for Unreal check for 100 centimetres at default units. Inspect axis conversion on both sides before changing scale or orientation. Avoid applying a conversion twice. For animation, export the intended actions and verify root motion.

### Common Export Issues
- **Scale Mismatch**: Ensure correct scale factor for target engine
- **Rotation Issues**: Check forward and up axis settings
- **Material Export**: Materials may need to be recreated in target engine
- **Animation Export**: Ensure animations are baked and exported
- **Texture Paths**: Use relative paths for textures
