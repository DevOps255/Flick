package com.flick.app.ui.home

import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.outlined.Menu
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.flick.app.R
import com.flick.app.core.FileCategory
import com.flick.app.core.StorageSpace
import com.flick.app.data.db.FileRecordEntity
import com.flick.app.data.db.FriendEntity
import com.flick.app.ui.components.Avatar
import com.flick.app.ui.components.FileThumb
import com.flick.app.ui.components.formatBytes
import com.flick.app.ui.openFile
import com.flick.app.ui.send.FileGrid
import com.flick.app.ui.send.FileList
import com.flick.app.ui.send.Missing
import com.flick.app.ui.send.PermissionCard
import com.flick.app.ui.send.SearchField
import com.flick.app.ui.send.SelectionBar
import com.flick.app.core.FileSort
import com.flick.app.ui.send.CategoryGrid
import com.flick.app.ui.send.SendViewModel
import com.flick.app.ui.send.SortMenu
import com.flick.app.ui.send.categoryStyle
import com.flick.app.ui.send.openAllFilesAccess
import com.flick.app.ui.send.openAppInfo
import com.flick.app.ui.theme.Accent
import com.flick.app.ui.theme.Coral
import com.flick.app.ui.theme.Ink
import com.flick.app.ui.theme.Outline
import com.flick.app.ui.theme.Sun
import com.flick.app.ui.theme.pressable
import kotlin.math.roundToInt

/**
 * The first screen, and the place where files are chosen: the name and the profile, a search field, the space left
 * on the phone, then one tab for each category of files. The first tab holds what came or went recently. A tab of a
 * category lists its files, the user ticks them, and the bar at the bottom sends them from the Nearby screen.
 */
@Composable
fun HomeScreen(
    onSend: () -> Unit,
    onProfile: () -> Unit,
    viewModel: HomeViewModel = hiltViewModel(),
    sendViewModel: SendViewModel = hiltViewModel(),
) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val files by sendViewModel.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        viewModel.refreshStorage()
        sendViewModel.refresh()
    }

    var typed by remember { mutableStateOf("") }
    LaunchedEffect(files.query) { if (files.query.isEmpty() && typed.isNotEmpty()) typed = "" }
    // Back leaves a category or a search first, and only then the app.
    BackHandler(enabled = files.category != null || files.query.isNotBlank()) {
        typed = ""
        sendViewModel.open(null)
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).statusBarsPadding()) {
        if (files.showsCards) {
            Header(photoPath = state.profile?.photoPath, name = state.profile?.name.orEmpty(), onProfile = onProfile)
        } else {
            CategoryBar(files.category?.let { categoryStyle(it).label } ?: "Search", files.grid, files.sort, sendViewModel) {
                typed = ""
                sendViewModel.open(null)
            }
        }
        SearchField(typed, Modifier.padding(horizontal = 20.dp)) {
            typed = it
            sendViewModel.setQuery(it)
        }
        Spacer(Modifier.height(12.dp))
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when {
                files.showsCards -> CardsPage(state, viewModel, sendViewModel)
                files.missing == Missing.AllFilesAccess -> PermissionCard(
                    text = "Android asks you to allow access to all files before Flick can list your files. Allow it on the page that opens, then come back.",
                    onAllow = { openAllFilesAccess(context) },
                    onOpenInfo = { openAppInfo(context) },
                )
                files.loading && files.files.isEmpty() -> CircularProgressIndicator(Modifier.align(Alignment.Center), color = Accent)
                files.files.isEmpty() -> Text(
                    if (files.query.isBlank()) "No files here." else "Nothing looks like \"${files.query}\".",
                    modifier = Modifier.align(Alignment.Center),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                files.grid -> FileGrid(files, sendViewModel::toggle)
                else -> FileList(files, sendViewModel::toggle)
            }
        }
        SelectionBar(files, sendViewModel, onSend)
    }
}

/** The bar of an open category: back to the categories, its name, and how the files are shown. */
@Composable
private fun CategoryBar(title: String, grid: Boolean, sort: FileSort, viewModel: SendViewModel, onBack: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
        Text(title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
        IconButton(onClick = viewModel::toggleGrid) {
            // The icon shows the mode the tap switches to.
            Icon(if (grid) Icons.Outlined.Menu else Icons.Outlined.GridView, contentDescription = if (grid) "Show as list" else "Show as grid")
        }
        SortMenu(sort, viewModel::setSort)
    }
}

/** The first page: the space left on the phone, every category as a large card, then what came or went recently. */
@Composable
private fun CardsPage(state: HomeUiState, viewModel: HomeViewModel, sendViewModel: SendViewModel) {
    LazyColumn(contentPadding = PaddingValues(start = 20.dp, end = 20.dp, bottom = 24.dp)) {
        state.storage?.let { item { StorageCard(it); Spacer(Modifier.height(16.dp)) } }
        item { CategoryGrid(sendViewModel::open) }
        item { Spacer(Modifier.height(24.dp)) }
        item { SectionTitle("Recent files") }
        if (state.recentFiles.isEmpty()) {
            item { EmptyHint("Files you send or receive show up here.") }
        } else {
            items(state.recentFiles, key = { it.id }) { RecentFileRow(it, viewModel::remove) }
        }
        if (state.friends.isNotEmpty()) {
            item { Spacer(Modifier.height(16.dp)) }
            item { SectionTitle("Favourite friends") }
            item { FriendsRow(state.friends) }
        }
    }
}

@Composable
private fun Header(photoPath: String?, name: String, onProfile: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(top = 16.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        // The mark is the tile with the F, and the name sits next to it.
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
            Image(painterResource(R.drawable.ic_flick_logo), contentDescription = "Flick", modifier = Modifier.size(40.dp))
            Text("Flick", fontSize = 28.sp, fontWeight = FontWeight.Bold, color = Ink, modifier = Modifier.padding(start = 10.dp))
        }
        Box(Modifier.pressable(onProfile)) { Avatar(name.ifBlank { "You" }, size = 44.dp, photoPath = photoPath) }
    }
}

/** The space used on the phone, as a percentage and a bar. The numbers come from the main storage. */
@Composable
private fun StorageCard(space: StorageSpace, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(16.dp)
    val percent = (space.usedShare * 100).roundToInt()
    Column(
        modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface, shape).border(1.dp, Outline, shape).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(Modifier.fillMaxWidth()) {
            Text("Storage", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
            Text("$percent% used", style = MaterialTheme.typography.titleMedium)
        }
        Box(Modifier.fillMaxWidth().height(8.dp).background(MaterialTheme.colorScheme.background, RoundedCornerShape(4.dp))) {
            val fill = if (space.usedShare > 0.9f) Coral else if (space.usedShare > 0.75f) Sun else Accent
            Box(Modifier.fillMaxWidth(space.usedShare).height(8.dp).background(fill, RoundedCornerShape(4.dp)))
        }
        Text("${formatBytes(space.freeBytes)} free of ${formatBytes(space.totalBytes)}", style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
private fun SectionTitle(text: String) {
    Text(text, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(bottom = 12.dp))
}

@Composable
private fun EmptyHint(text: String) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun FriendsRow(friends: List<FriendEntity>) {
    LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        items(friends, key = { it.flickId }) { friend ->
            Column(
                Modifier
                    .width(94.dp)
                    .border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(16.dp))
                    .padding(vertical = 14.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Avatar(friend.name, size = 52.dp)
                Spacer(Modifier.height(8.dp))
                Text(friend.name.substringBefore(" "), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            }
        }
    }
}

/** One sent or received file. Tapping opens it. The menu opens it, removes it from the list, or deletes it. */
@Composable
private fun RecentFileRow(item: FileRecordEntity, onRemove: (FileRecordEntity, Boolean) -> Unit) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    val whenText = DateUtils.getRelativeTimeSpanString(item.atMs, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS)
    val who = if (item.received) "From ${item.peerName}" else "To ${item.peerName}"
    Row(
        Modifier
            .fillMaxWidth()
            .padding(bottom = 10.dp)
            .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(16.dp))
            .pressable({ openFile(context, item.uri, item.mime) })
            .padding(start = 10.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FileThumb(item.uri, item.mime, null, size = 48.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(item.name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("$who · ${formatBytes(item.sizeBytes)} · $whenText", style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box {
            IconButton(onClick = { menu = true }) { Icon(Icons.Outlined.MoreVert, contentDescription = "More") }
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                DropdownMenuItem(text = { Text("Open") }, onClick = { menu = false; openFile(context, item.uri, item.mime) })
                DropdownMenuItem(text = { Text("Remove from list") }, onClick = { menu = false; onRemove(item, false) })
                if (item.received) {
                    DropdownMenuItem(text = { Text("Delete file from phone") }, onClick = { menu = false; onRemove(item, true) })
                }
            }
        }
    }
}
