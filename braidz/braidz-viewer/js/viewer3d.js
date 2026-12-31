let viewer = null;

function getThree() {
    if (!window.THREE) {
        throw new Error("Three.js is not loaded");
    }
    return window.THREE;
}

function trajectoryColor(THREE, index) {
    const hue = (index * 137.508) % 360;
    return new THREE.Color(`hsl(${hue}, 68%, 54%)`);
}

function clearViewer() {
    if (!viewer) {
        return;
    }
    cancelAnimationFrame(viewer.animationId);
    window.removeEventListener("resize", viewer.resizeHandler);
    viewer.renderer.dispose();
    viewer.container.innerHTML = "";
    viewer = null;
}

function extentCenter(lim) {
    return (lim[0] + lim[1]) / 2;
}

function extentSize(lim) {
    const size = Math.abs(lim[1] - lim[0]);
    return size > 0 ? size : 1;
}

function makePerspectiveCamera(THREE, width, height, center, maxExtent) {
    const camera = new THREE.PerspectiveCamera(45, width / height, maxExtent * 0.001, maxExtent * 200);
    camera.position.set(center.x + maxExtent * 1.4, center.y - maxExtent * 1.8, center.z + maxExtent * 1.1);
    camera.up.set(0, 0, 1);
    camera.lookAt(center);
    return camera;
}

function makeOrthographicCamera(THREE, width, height, center, maxExtent, preset) {
    const aspect = width / height;
    const halfHeight = maxExtent * 0.72;
    const halfWidth = halfHeight * aspect;
    const camera = new THREE.OrthographicCamera(
        -halfWidth,
        halfWidth,
        halfHeight,
        -halfHeight,
        -maxExtent * 200,
        maxExtent * 200,
    );

    if (preset === "top-xy") {
        camera.position.set(center.x, center.y, center.z + maxExtent * 3);
        camera.up.set(0, 1, 0);
    } else {
        camera.position.set(center.x, center.y - maxExtent * 3, center.z);
        camera.up.set(0, 0, 1);
    }
    camera.lookAt(center);
    return camera;
}

function cameraColor(THREE, index) {
    const hue = (index * 137.508 + 40) % 360;
    return new THREE.Color(`hsl(${hue}, 70%, 62%)`);
}

// World-space point for an image-plane pixel at forward distance `z`.
function pixelToWorld(THREE, cam, px, py, z) {
    const a = (px - cam.cx) / cam.fx;
    const b = (py - cam.cy) / cam.fy;
    return new THREE.Vector3(
        cam.center[0] + z * (a * cam.right[0] + b * cam.down[0] + cam.forward[0]),
        cam.center[1] + z * (a * cam.right[1] + b * cam.down[1] + cam.forward[1]),
        cam.center[2] + z * (a * cam.right[2] + b * cam.down[2] + cam.forward[2]),
    );
}

// Camera name as plain text, in the camera's colour shifted toward the page's
// text colour for contrast. A thin halo in the background colour keeps it
// readable where it crosses lines, without hiding the scene behind a box.
function makeLabelSprite(THREE, text, color, style) {
    const fontPx = 12;
    const pad = 3;
    const ratio = window.devicePixelRatio || 1;
    const font = `600 ${fontPx * ratio}px sans-serif`;
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d");
    ctx.font = font;
    canvas.width = Math.ceil(ctx.measureText(text).width + 2 * pad * ratio);
    canvas.height = Math.ceil((fontPx + 2 * pad) * ratio);
    // Resizing the canvas resets the context state.
    ctx.font = font;
    ctx.textBaseline = "middle";
    ctx.lineJoin = "round";
    ctx.lineWidth = 2 * ratio;
    ctx.strokeStyle = style.halo;
    ctx.strokeText(text, pad * ratio, canvas.height / 2);
    ctx.fillStyle = `#${color.clone().lerp(new THREE.Color(style.text), 0.5).getHexString()}`;
    ctx.fillText(text, pad * ratio, canvas.height / 2);

    const texture = new THREE.CanvasTexture(canvas);
    texture.minFilter = THREE.LinearFilter;
    const material = new THREE.SpriteMaterial({ map: texture, transparent: true, depthTest: false });
    const sprite = new THREE.Sprite(material);
    // Anchor below the text so the label sits just above the camera centre
    // rather than on top of it.
    sprite.center.set(0.5, -0.3);
    sprite.userData.aspect = canvas.width / canvas.height;
    // On-screen height in CSS pixels; the rescale before each render
    // (updateLabelScales) keeps the label this size regardless of zoom.
    sprite.userData.pixelHeight = canvas.height / ratio;
    return sprite;
}

// Rescale billboard labels so each occupies a fixed number of screen pixels,
// rather than scaling with distance like a world-space object.
function updateLabelScales(THREE, camera, labels, viewportHeightPx) {
    if (!labels || labels.length === 0 || viewportHeightPx <= 0) {
        return;
    }
    const viewDirection = camera.getWorldDirection(new THREE.Vector3());
    const toLabel = new THREE.Vector3();
    labels.forEach((label) => {
        let worldPerPixel;
        if (camera.isOrthographicCamera) {
            worldPerPixel = ((camera.top - camera.bottom) / camera.zoom) / viewportHeightPx;
        } else {
            // Perspective size depends on the depth along the view direction,
            // not on the distance to the camera.
            const depth = toLabel.copy(label.position).sub(camera.position).dot(viewDirection);
            worldPerPixel = (2 * depth * Math.tan((camera.fov * Math.PI / 180) / 2)) / viewportHeightPx;
        }
        const worldHeight = label.userData.pixelHeight * worldPerPixel;
        label.scale.set(worldHeight * label.userData.aspect, worldHeight, 1);
    });
}

// Draw camera frustums in the style of rerun's 3D view: a rectangle at the
// image plane connected back to the camera center, plus an "up" triangle.
function drawCameras(THREE, scene, cameras, maxExtent, labels, labelStyle) {
    if (!cameras || cameras.length === 0) {
        return;
    }
    const z = maxExtent * 0.16;

    cameras.forEach((cam, index) => {
        if (!Number.isFinite(cam.fx) || !Number.isFinite(cam.fy) || cam.fx === 0 || cam.fy === 0) {
            return;
        }
        const color = cameraColor(THREE, index);
        const apex = new THREE.Vector3(cam.center[0], cam.center[1], cam.center[2]);
        const w = cam.width;
        const h = cam.height;

        const c0 = pixelToWorld(THREE, cam, 0, 0, z);
        const c1 = pixelToWorld(THREE, cam, 0, h, z);
        const c2 = pixelToWorld(THREE, cam, w, h, z);
        const c3 = pixelToWorld(THREE, cam, w, 0, z);

        const material = new THREE.LineBasicMaterial({ color, linewidth: 2 });

        // Frustum edges: rectangle corners tied back to the camera center.
        const frustum = [c0, c1, apex, c2, c3, apex, c0, c3, apex];
        scene.add(new THREE.Line(new THREE.BufferGeometry().setFromPoints(frustum), material));
        // Remaining far-plane edge.
        scene.add(new THREE.Line(new THREE.BufferGeometry().setFromPoints([c1, c2]), material));

        // Up-direction triangle above the image-plane top edge.
        const t0 = pixelToWorld(THREE, cam, 0.4 * w, 0, z);
        const t1 = pixelToWorld(THREE, cam, 0.5 * w, -0.1 * w, z);
        const t2 = pixelToWorld(THREE, cam, 0.6 * w, 0, z);
        scene.add(new THREE.Line(new THREE.BufferGeometry().setFromPoints([t0, t1, t2]), material));

        if (cam.name) {
            const label = makeLabelSprite(THREE, cam.name, color, labelStyle);
            label.position.copy(apex);
            scene.add(label);
            labels.push(label);
        }
    });
}

export function renderTrajectories3d(containerId, trajectories, cameras, bounds) {
    const THREE = getThree();
    const container = document.getElementById(containerId);
    if (!container) {
        throw new Error(`3D container not found: ${containerId}`);
    }

    clearViewer();

    const initialWidth = Math.max(container.clientWidth, 320);
    const initialHeight = Math.max(container.clientHeight, 320);
    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(window.devicePixelRatio || 1);
    renderer.setClearColor(0x000000, 0);
    renderer.setSize(initialWidth, initialHeight);
    renderer.domElement.style.display = "block";
    renderer.domElement.style.width = "100%";
    renderer.domElement.style.height = "100%";
    container.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const center = new THREE.Vector3(
        extentCenter(bounds.x),
        extentCenter(bounds.y),
        extentCenter(bounds.z),
    );
    const maxExtent = Math.max(extentSize(bounds.x), extentSize(bounds.y), extentSize(bounds.z));

    const cameraRef = {
        camera: makePerspectiveCamera(THREE, initialWidth, initialHeight, center, maxExtent),
    };

    scene.add(new THREE.AmbientLight(0xffffff, 0.92));

    const grid = new THREE.GridHelper(maxExtent * 1.35, 10, 0x6f7d91, 0xc3ccd8);
    grid.rotation.x = Math.PI / 2;
    grid.position.copy(center);
    grid.position.z = bounds.z[0];
    scene.add(grid);

    const axes = new THREE.AxesHelper(maxExtent * 0.45);
    axes.position.copy(center);
    scene.add(axes);

    const labels = [];
    const pageStyle = getComputedStyle(container);
    const labelStyle = {
        halo: pageStyle.getPropertyValue("--panel-muted").trim() || "#ffffff",
        text: pageStyle.getPropertyValue("--text").trim() || "#000000",
    };
    drawCameras(THREE, scene, cameras, maxExtent, labels, labelStyle);

    trajectories.forEach((traj, index) => {
        const count = Math.min(traj.x.length, traj.y.length, traj.z.length);
        if (count < 2) {
            return;
        }

        const points = [];
        for (let i = 0; i < count; i += 1) {
            points.push(new THREE.Vector3(traj.x[i], traj.y[i], traj.z[i]));
        }

        const geometry = new THREE.BufferGeometry().setFromPoints(points);
        const material = new THREE.LineBasicMaterial({
            color: trajectoryColor(THREE, index),
            linewidth: 2,
        });
        scene.add(new THREE.Line(geometry, material));
    });

    // The scene only changes when the view does, so draw on demand instead of
    // on every animation frame.
    let renderQueued = false;
    function requestRender() {
        if (renderQueued) {
            return;
        }
        renderQueued = true;
        viewer.animationId = requestAnimationFrame(() => {
            renderQueued = false;
            updateLabelScales(THREE, cameraRef.camera, labels, renderer.domElement.clientHeight || initialHeight);
            renderer.render(scene, cameraRef.camera);
        });
    }

    function onResize() {
        const width = Math.max(container.clientWidth, 320);
        const height = Math.max(container.clientHeight, 320);
        resizeCamera(cameraRef.camera, width, height, maxExtent);
        renderer.setSize(width, height);
        requestRender();
    }

    viewer = {
        animationId: 0,
        cameraRef,
        center,
        container,
        maxExtent,
        preset: "free",
        resizeHandler: onResize,
        renderer,
    };
    // Positions the camera and requests the first render.
    viewer.controls = createViewControls(THREE, cameraRef, renderer.domElement, center, maxExtent, requestRender);
    window.addEventListener("resize", onResize, { passive: true });
    renderer.domElement.addEventListener("dblclick", () => setTrajectoryView(viewer.preset));
    setTrajectoryViewStatus("Free view, perspective");
}

export function setTrajectoryView(preset) {
    if (!viewer) {
        throw new Error("3D viewer is not initialized");
    }

    const THREE = getThree();
    const width = Math.max(viewer.container.clientWidth, 320);
    const height = Math.max(viewer.container.clientHeight, 320);
    let label;

    if (preset === "top-xy") {
        viewer.cameraRef.camera = makeOrthographicCamera(
            THREE,
            width,
            height,
            viewer.center,
            viewer.maxExtent,
            "top-xy",
        );
        label = "Top-view (XY), orthographic";
    } else if (preset === "side-xz") {
        viewer.cameraRef.camera = makeOrthographicCamera(
            THREE,
            width,
            height,
            viewer.center,
            viewer.maxExtent,
            "side-xz",
        );
        label = "Side-view (XZ), orthographic";
    } else if (preset === "free") {
        viewer.cameraRef.camera = makePerspectiveCamera(
            THREE,
            width,
            height,
            viewer.center,
            viewer.maxExtent,
        );
        label = "Free view, perspective";
    } else {
        throw new Error(`Unknown 3D view preset: ${preset}`);
    }

    viewer.preset = preset;
    viewer.controls.reset();
    setTrajectoryViewStatus(label, preset);
}

function resizeCamera(camera, width, height, maxExtent) {
    if (camera.isOrthographicCamera) {
        const aspect = width / height;
        const halfHeight = maxExtent * 0.72;
        const halfWidth = halfHeight * aspect;
        camera.left = -halfWidth;
        camera.right = halfWidth;
        camera.top = halfHeight;
        camera.bottom = -halfHeight;
    } else {
        camera.aspect = width / height;
    }
    camera.updateProjectionMatrix();
}

function setTrajectoryViewStatus(text, preset = "free") {
    const node = document.getElementById("trajectory-view-status");
    if (node) {
        node.textContent = text;
    }
    document.querySelectorAll("[data-view-preset]").forEach((button) => {
        button.classList.toggle("is-active", button.dataset.viewPreset === preset);
    });
}

// Direct-manipulation view controls: what is under the pointer stays under the
// pointer while panning and zooming, and nothing keeps moving after release.
//
//   drag                      rotate (pan in the orthographic top and side views)
//   right-, middle-, or
//   Shift/Ctrl/Cmd+drag       pan
//   wheel, pinch              zoom about the pointer
//   one finger / two fingers  rotate / pan and pinch-zoom
function createViewControls(THREE, cameraRef, domElement, center, sceneScale, onChange) {
    const target = new THREE.Vector3();
    // Perspective view: the camera sits on a sphere around `target`, with the
    // world Z axis up.
    let azimuth = 0;
    let elevation = 0;
    let distance = 1;
    // Orthographic views: a fixed viewing direction, zoomed with `camera.zoom`.
    const orthoOffset = new THREE.Vector3();
    const maxElevation = Math.PI / 2 - 0.01;

    function viewHeight() {
        return Math.max(domElement.clientHeight, 1);
    }

    function reset() {
        const camera = cameraRef.camera;
        target.copy(center);
        const offset = camera.position.clone().sub(target);
        if (camera.isOrthographicCamera) {
            orthoOffset.copy(offset);
        } else {
            distance = offset.length();
            azimuth = Math.atan2(offset.y, offset.x);
            elevation = Math.asin(offset.z / distance);
        }
        apply();
    }

    function apply() {
        const camera = cameraRef.camera;
        if (camera.isOrthographicCamera) {
            camera.position.copy(target).add(orthoOffset);
        } else {
            const horizontal = distance * Math.cos(elevation);
            camera.position.set(
                target.x + horizontal * Math.cos(azimuth),
                target.y + horizontal * Math.sin(azimuth),
                target.z + distance * Math.sin(elevation),
            );
        }
        camera.lookAt(target);
        onChange();
    }

    // World-space size of one CSS pixel in the plane through `target` that
    // faces the camera.
    function worldPerPixel() {
        const camera = cameraRef.camera;
        if (camera.isOrthographicCamera) {
            return (camera.top - camera.bottom) / camera.zoom / viewHeight();
        }
        return (2 * distance * Math.tan((camera.fov * Math.PI / 180) / 2)) / viewHeight();
    }

    // Move `target` by a screen-space offset in CSS pixels (x right, y down).
    function shiftTarget(pixelX, pixelY) {
        const camera = cameraRef.camera;
        const scale = worldPerPixel();
        const right = new THREE.Vector3(1, 0, 0).applyQuaternion(camera.quaternion);
        const up = new THREE.Vector3(0, 1, 0).applyQuaternion(camera.quaternion);
        target.addScaledVector(right, pixelX * scale).addScaledVector(up, -pixelY * scale);
    }

    function pan(pixelDx, pixelDy) {
        shiftTarget(-pixelDx, -pixelDy);
        apply();
    }

    function orbit(pixelDx, pixelDy) {
        const anglePerPixel = (2 * Math.PI) / viewHeight();
        azimuth -= pixelDx * anglePerPixel;
        elevation = Math.max(-maxElevation, Math.min(maxElevation, elevation + pixelDy * anglePerPixel));
        apply();
    }

    // Scale the view by `factor` (< 1 zooms in), keeping the point under the
    // given client position fixed on screen.
    function zoomAt(factor, clientX, clientY) {
        const camera = cameraRef.camera;
        const rect = domElement.getBoundingClientRect();
        const fromCenterX = clientX - (rect.left + rect.width / 2);
        const fromCenterY = clientY - (rect.top + rect.height / 2);
        let applied;
        if (camera.isOrthographicCamera) {
            const zoom = Math.max(0.05, Math.min(200, camera.zoom / factor));
            applied = camera.zoom / zoom;
        } else {
            const newDistance = Math.max(sceneScale * 0.01, Math.min(sceneScale * 50, distance * factor));
            applied = newDistance / distance;
        }
        // Uses the scale before zooming: the point under the pointer is this
        // far from `target`, and must stay under the pointer afterwards.
        shiftTarget(fromCenterX * (1 - applied), fromCenterY * (1 - applied));
        if (camera.isOrthographicCamera) {
            camera.zoom /= applied;
            camera.updateProjectionMatrix();
        } else {
            distance *= applied;
        }
        apply();
    }

    const pointers = new Map();
    let mode = "none";

    function singlePointerMode(event) {
        const wantsPan = (event.pointerType === "mouse" && event.button !== 0)
            || event.shiftKey || event.ctrlKey || event.metaKey;
        return wantsPan || cameraRef.camera.isOrthographicCamera ? "pan" : "orbit";
    }

    function twoPointerGeometry() {
        const [a, b] = [...pointers.values()];
        return {
            x: (a.x + b.x) / 2,
            y: (a.y + b.y) / 2,
            spread: Math.max(Math.hypot(a.x - b.x, a.y - b.y), 1),
        };
    }

    function onPointerDown(event) {
        if (pointers.size >= 2) {
            return;
        }
        domElement.setPointerCapture(event.pointerId);
        pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
        mode = pointers.size === 2 ? "two-finger" : singlePointerMode(event);
        domElement.style.cursor = "grabbing";
        event.preventDefault();
    }

    function onPointerMove(event) {
        const pointer = pointers.get(event.pointerId);
        if (!pointer) {
            return;
        }
        const before = pointers.size === 2 ? twoPointerGeometry() : null;
        const dx = event.clientX - pointer.x;
        const dy = event.clientY - pointer.y;
        pointer.x = event.clientX;
        pointer.y = event.clientY;

        if (mode === "two-finger") {
            const after = twoPointerGeometry();
            pan(after.x - before.x, after.y - before.y);
            zoomAt(before.spread / after.spread, after.x, after.y);
        } else if (mode === "pan") {
            pan(dx, dy);
        } else if (mode === "orbit") {
            orbit(dx, dy);
        }
        event.preventDefault();
    }

    function onPointerUp(event) {
        if (!pointers.delete(event.pointerId)) {
            return;
        }
        if (domElement.hasPointerCapture(event.pointerId)) {
            domElement.releasePointerCapture(event.pointerId);
        }
        if (pointers.size === 1) {
            // One finger of a two-finger gesture remains: carry on with it.
            mode = cameraRef.camera.isOrthographicCamera ? "pan" : "orbit";
        } else {
            mode = "none";
            domElement.style.cursor = "grab";
        }
    }

    function onWheel(event) {
        event.preventDefault();
        let delta = event.deltaY;
        if (event.deltaMode === 1) {
            delta *= 16; // lines
        } else if (event.deltaMode === 2) {
            delta *= viewHeight(); // pages
        }
        // A trackpad pinch arrives as a wheel event with ctrlKey set and much
        // smaller deltas than scrolling.
        const gain = event.ctrlKey ? 0.01 : 0.0015;
        zoomAt(Math.exp(delta * gain), event.clientX, event.clientY);
    }

    // Safari reports a trackpad pinch as gesture events instead of ctrl+wheel.
    let gestureScale = 1;
    function onGestureStart(event) {
        event.preventDefault();
        gestureScale = event.scale;
    }
    function onGestureChange(event) {
        event.preventDefault();
        zoomAt(gestureScale / event.scale, event.clientX, event.clientY);
        gestureScale = event.scale;
    }

    domElement.style.cursor = "grab";
    // Keep touch gestures for the view instead of scrolling the page.
    domElement.style.touchAction = "none";
    domElement.addEventListener("contextmenu", (event) => event.preventDefault());
    domElement.addEventListener("pointerdown", onPointerDown);
    domElement.addEventListener("pointermove", onPointerMove);
    domElement.addEventListener("pointerup", onPointerUp);
    domElement.addEventListener("pointercancel", onPointerUp);
    domElement.addEventListener("wheel", onWheel, { passive: false });
    domElement.addEventListener("gesturestart", onGestureStart);
    domElement.addEventListener("gesturechange", onGestureChange);

    reset();

    return { reset };
}
