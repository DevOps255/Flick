package com.flick.app.ui

import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Public
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Public
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.TextButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import com.flick.app.ui.effects.AirDropEffect
import com.flick.app.ui.effects.AirDropHost
import com.flick.app.ui.effects.LocalAirDrop
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.flick.app.ui.home.HomeScreen
import com.flick.app.ui.nearby.NearbyScreen
import com.flick.app.ui.profile.ProfileScreen
import com.flick.app.ui.theme.Accent
import com.flick.app.ui.theme.Ink
import com.flick.app.ui.theme.Motion
import com.flick.app.ui.transfer.ReceiveOverlay
import com.flick.app.ui.transfer.TransferScreen

private const val SLIDE_MS = 280

@Composable
fun FlickApp(appViewModel: AppViewModel = hiltViewModel()) {
    val incoming by appViewModel.incoming.collectAsStateWithLifecycle()
    val problem by appViewModel.problem.collectAsStateWithLifecycle()
    val selectedFiles by appViewModel.selectedFiles.collectAsStateWithLifecycle()
    val nav = rememberNavController()
    val effect = remember { AirDropEffect() }
    val context = LocalContext.current

    val permissionLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        appViewModel.setPermissionsGranted(Permissions.hasBluetooth(context))
    }
    // Discovery starts with the app, so ask for everything right away.
    LaunchedEffect(Unit) {
        val missing = Permissions.all().filter { ContextCompat.checkSelfPermission(context, it) != PackageManager.PERMISSION_GRANTED }
        appViewModel.setPermissionsGranted(Permissions.hasBluetooth(context))
        if (missing.isNotEmpty()) permissionLauncher.launch(missing.toTypedArray())
    }

    // The effect plays when the link to the paired phone is really up, on both phones.
    // The file stands out in the middle of the screen while the background blurs.
    LaunchedEffect(Unit) {
        appViewModel.associations.collect { peer ->
            // While a file moves, a gesture does nothing: no effect and no second send.
            if (appViewModel.transferBusy()) return@collect
            val files = appViewModel.selectedFiles.value
            // A send starts by itself only from the Nearby screen. From any other screen the phones just pair, so
            // choosing another file in the menu is never interrupted by a gesture.
            val onNearbyNow = nav.currentDestination?.hasRoute<NearbyRoute>() == true
            if (files.isNotEmpty() && onNearbyNow) {
                effect.play(title = files.first().name + if (files.size > 1) " and ${files.size - 1} more" else "", subtitle = "Sending to ${peer.name}")
                // The files were chosen before the phones met: bringing them together is the whole gesture.
                // The send starts now, while the effect plays and the phones stay together.
                nav.navigate(TransferRoute(peer.id))
            } else {
                effect.play(title = "Connected to ${peer.name}", subtitle = if (files.isEmpty()) "Ready to receive" else "Ready to send")
            }
        }
    }

    val destination = nav.currentBackStackEntryAsState().value?.destination
    val onHome = destination?.hasRoute<HomeRoute>() == true
    val onNearby = destination?.hasRoute<NearbyRoute>() == true
    val onProfile = destination?.hasRoute<ProfileRoute>() == true

    fun switchTab(route: Any) = nav.navigate(route) {
        popUpTo(nav.graph.findStartDestination().id) { saveState = true }
        launchSingleTop = true
        restoreState = true
    }

    CompositionLocalProvider(LocalAirDrop provides effect) {
        AirDropHost(
            effect = effect,
            modifier = Modifier.fillMaxSize(),
            // Drawn above the effect, so these are never blurred or stretched.
            foreground = {
                incoming?.let { ReceiveOverlay(it, onDone = appViewModel::dismissIncoming) }
                problem?.let { ProblemBanner(it, onDismiss = appViewModel::dismissProblem, modifier = Modifier.align(Alignment.TopCenter)) }
            },
        ) {
            Scaffold(
                contentWindowInsets = WindowInsets(0),
                containerColor = MaterialTheme.colorScheme.background,
                bottomBar = {
                    AnimatedVisibility(visible = onHome || onNearby || onProfile, enter = fadeIn(Motion.enter(150)), exit = fadeOut(Motion.enter(120))) {
                        BottomBar(onHome = onHome, onNearby = onNearby, onProfile = onProfile, onSelect = ::switchTab)
                    }
                },
            ) { inner ->
                NavHost(
                    navController = nav,
                    startDestination = HomeRoute,
                    modifier = Modifier.fillMaxSize().padding(bottom = inner.calculateBottomPadding()),
                    enterTransition = { fadeIn(Motion.enter(150)) },
                    exitTransition = { fadeOut(Motion.enter(100)) },
                ) {
                    composable<HomeRoute> {
                        // The ticked files wait in the selection, and the nearby screen sends them to the closest phone.
                        HomeScreen(
                            onSend = { switchTab(NearbyRoute) },
                            onProfile = { switchTab(ProfileRoute) },
                        )
                    }
                    composable<NearbyRoute> {
                        NearbyScreen(
                            onOpenTransfer = { ids -> nav.navigate(TransferRoute(ids.joinToString(","))) },
                            // The files are chosen on the home screen, which is the file browser.
                            onChooseFiles = { switchTab(HomeRoute) },
                        )
                    }
                    composable<ProfileRoute> { ProfileScreen() }
                    // Enters from the right and leaves to the right, so back feels like the reverse of forward.
                    composable<TransferRoute>(
                        enterTransition = { slideInHorizontally(tween(SLIDE_MS, easing = Motion.EaseOut)) { it } },
                        popExitTransition = { slideOutHorizontally(tween(SLIDE_MS, easing = Motion.EaseOut)) { it } },
                    ) {
                        TransferScreen(onClose = { nav.popBackStack() })
                    }
                }
            }
        }
    }
}

/**
 * The bar of the three main screens. It is the standard bottom navigation of Material 3: every destination keeps its
 * label under its icon, the current one has a filled icon, the colour of the brand and a soft indicator behind it,
 * and a thin line separates the bar from the content. The system gesture area is handled by the bar itself.
 */
@Composable
private fun BottomBar(onHome: Boolean, onNearby: Boolean, onProfile: Boolean, onSelect: (Any) -> Unit) {
    Column {
        Box(Modifier.fillMaxWidth().height(1.dp).background(MaterialTheme.colorScheme.outline.copy(alpha = 0.6f)))
        NavigationBar(containerColor = MaterialTheme.colorScheme.surface, tonalElevation = 0.dp) {
            BarItem("Files", Icons.Outlined.Folder, Icons.Filled.Folder, onHome) { onSelect(HomeRoute) }
            BarItem("Nearby", Icons.Outlined.Public, Icons.Filled.Public, onNearby) { onSelect(NearbyRoute) }
            BarItem("Profile", Icons.Outlined.Person, Icons.Filled.Person, onProfile) { onSelect(ProfileRoute) }
        }
    }
}

@Composable
private fun RowScope.BarItem(label: String, icon: ImageVector, selectedIcon: ImageVector, selected: Boolean, onClick: () -> Unit) {
    NavigationBarItem(
        selected = selected,
        onClick = onClick,
        icon = { Icon(if (selected) selectedIcon else icon, contentDescription = null) },
        label = { Text(label, fontSize = 12.sp, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium) },
        alwaysShowLabel = true,
        colors = NavigationBarItemDefaults.colors(
            selectedIconColor = Ink,
            selectedTextColor = Ink,
            indicatorColor = Accent.copy(alpha = 0.16f),
            unselectedIconColor = Ink.copy(alpha = 0.7f),
            unselectedTextColor = Ink.copy(alpha = 0.7f),
        ),
    )
}


/** Shows a failure on screen so it can be read, photographed and reported instead of closing the app. */
@Composable
private fun ProblemBanner(text: String, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier
            .statusBarsPadding()
            .padding(12.dp)
            .background(MaterialTheme.colorScheme.errorContainer, RoundedCornerShape(16.dp))
            .padding(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Flick hit a problem", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onErrorContainer)
            Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer)
        }
        TextButton(onClick = onDismiss) { Text("Close") }
    }
}
