package com.flick.app.ui.send

import android.content.Context
import androidx.compose.foundation.border
import com.flick.app.ui.theme.Green
import com.flick.app.ui.theme.Indigo
import com.flick.app.ui.theme.Outline
import com.flick.app.ui.theme.Violet
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.os.Build
import android.text.format.DateUtils
import android.app.Activity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import com.flick.app.ui.components.ScrollJump
import kotlinx.coroutines.launch
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.Apps
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.FileDownload
import androidx.compose.material.icons.outlined.GridView
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Menu
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.SwapVert
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.flick.app.core.DeviceFile
import com.flick.app.core.FileCategory
import com.flick.app.core.FileSort
import com.flick.app.core.SortKey
import com.flick.app.ui.components.FileThumb
import com.flick.app.ui.components.FlickButton
import com.flick.app.ui.components.IsoIcon
import com.flick.app.ui.components.formatBytes
import com.flick.app.ui.theme.Accent
import com.flick.app.ui.theme.Coral
import com.flick.app.ui.theme.Ink
import com.flick.app.ui.theme.Sun
import com.flick.app.ui.theme.Teal
import com.flick.app.ui.theme.pressable

/*
 * The parts of the file browser. The home screen assembles them: the search field, the tabs of categories, the list
 * or the grid of files, and the bar that sends what is ticked. The ticked files stay selected when the user moves
 * from one category to another, as the [SendViewModel] holds them.
 */

/** The bar at the bottom: what is ticked, and what to do with it. It shows nothing while nothing is ticked. */
@Composable
internal fun SelectionBar(state: SendUiState, viewModel: SendViewModel, onSend: () -> Unit) {
    var confirmDelete by remember { mutableStateOf(false) }
    val deleteLauncher = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) {
        if (it.resultCode == Activity.RESULT_OK) viewModel.finishDelete()
    }
    if (state.selected.isNotEmpty()) {
        val count = state.selected.size
        val deletable = state.selected.values.none { it.category == FileCategory.Apps }
        Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(horizontal = 20.dp, vertical = 12.dp)) {
            FlickButton(
                    "Send $count ${if (count == 1) "file" else "files"} (${formatBytes(state.selectedBytes)})",
                    Icons.AutoMirrored.Outlined.Send,
                    { viewModel.confirm(); onSend() },
                    Accent,
                    Modifier.fillMaxWidth(),
            )
            Row(Modifier.align(Alignment.CenterHorizontally)) {
                TextButton(onClick = viewModel::clearSelection) { Text("Clear selection") }
                if (deletable) {
                    TextButton(onClick = { confirmDelete = true }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
                }
            }
        }
        if (confirmDelete) {
            AlertDialog(
                    onDismissRequest = { confirmDelete = false },
                    title = { Text("Delete $count ${if (count == 1) "file" else "files"}?") },
                    text = { Text("They are removed from your phone. This cannot be undone.") },
                    confirmButton = {
                        TextButton(onClick = {
                            confirmDelete = false
                            viewModel.deleteSelected()?.let { deleteLauncher.launch(IntentSenderRequest.Builder(it).build()) }
                        }) { Text("Delete", color = MaterialTheme.colorScheme.error) }
                    },
                    dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
            )
        }
    }
}

/** Opens the settings page where the user allows access to all files. */
internal fun openAllFilesAccess(context: Context) {
    val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION)
    } else {
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS)
    }
    context.startActivity(intent.apply { data = Uri.fromParts("package", context.packageName, null) })
}

/** Opens the info page of the app, for a phone where the switch of the permission is grey. */
internal fun openAppInfo(context: Context) {
    val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
        data = Uri.fromParts("package", context.packageName, null)
    }
    context.startActivity(intent)
}

@Composable
internal fun SortMenu(current: FileSort, onPick: (FileSort) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) { Icon(Icons.Outlined.SwapVert, contentDescription = "Sort") }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            SORTS.forEach { (label, sort) ->
                DropdownMenuItem(
                    text = { Text(label, fontWeight = if (sort == current) FontWeight.Bold else FontWeight.Normal) },
                    onClick = { onPick(sort); open = false },
                )
            }
        }
    }
}

private val SORTS = listOf(
    "Newest first" to FileSort(SortKey.Date, descending = true),
    "Oldest first" to FileSort(SortKey.Date, descending = false),
    "Name A to Z" to FileSort(SortKey.Name, descending = false),
    "Name Z to A" to FileSort(SortKey.Name, descending = true),
    "Largest first" to FileSort(SortKey.Size, descending = true),
    "Smallest first" to FileSort(SortKey.Size, descending = false),
)

@Composable
internal fun SearchField(query: String, modifier: Modifier = Modifier, onChange: (String) -> Unit) {
    TextField(
        value = query,
        onValueChange = onChange,
        placeholder = { Text("Search your files") },
        leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
        trailingIcon = {
            if (query.isNotEmpty()) IconButton(onClick = { onChange("") }) { Icon(Icons.Outlined.Close, contentDescription = "Clear") }
        },
        singleLine = true,
        shape = RoundedCornerShape(16.dp),
        colors = TextFieldDefaults.colors(
            focusedContainerColor = Color.White,
            unfocusedContainerColor = Color.White,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
        ),
        modifier = modifier.fillMaxWidth().border(1.dp, Outline, RoundedCornerShape(16.dp)),
    )
}

// ---------------------------------------------------------------- categories

/** What a category card looks like: its name, its icon and picture. */
internal class CategoryStyle(val label: String, val icon: String, val fallback: ImageVector)

internal fun categoryStyle(category: FileCategory) = when (category) {
    FileCategory.Documents -> CategoryStyle("Documents", "icon_category_documents", Icons.Outlined.Description)
    FileCategory.Downloads -> CategoryStyle("Downloads", "icon_category_downloads", Icons.Outlined.FileDownload)
    FileCategory.Videos -> CategoryStyle("Videos", "icon_category_videos", Icons.Outlined.Movie)
    FileCategory.Audio -> CategoryStyle("Audio", "icon_category_audio", Icons.Outlined.MusicNote)
    FileCategory.Apps -> CategoryStyle("Apps", "icon_category_apps", Icons.Outlined.Apps)
    FileCategory.Images -> CategoryStyle("Images", "icon_category_images", Icons.Outlined.Image)
}

/** The categories, two by two. Each one is a large card that opens the files of the category. */
@Composable
internal fun CategoryGrid(onOpen: (FileCategory) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        FileCategory.entries.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                pair.forEach { CategoryCard(it, { onOpen(it) }, Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun CategoryCard(category: FileCategory, onClick: () -> Unit, modifier: Modifier) {
    val look = categoryStyle(category)
    val shape = RoundedCornerShape(20.dp)
    Box(
        modifier
            .height(112.dp)
            .background(Color.White, shape)
            .border(1.dp, Outline, shape)
            .pressable(onClick)
            .padding(16.dp)
    ) {
        Text(look.label, color = Ink, style = MaterialTheme.typography.titleMedium, modifier = Modifier.align(Alignment.TopStart))
        IsoIcon(look.icon, look.fallback, Modifier.size(56.dp).align(Alignment.BottomEnd), tint = Accent)
    }
}

@Composable
internal fun PermissionCard(text: String, onAllow: () -> Unit, onOpenInfo: () -> Unit) {
    Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Permission needed", style = MaterialTheme.typography.titleMedium)
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        FlickButton("Allow", Icons.Filled.Check, onAllow, Accent, Modifier.fillMaxWidth())
        TextButton(onClick = onOpenInfo) { Text("The switch is grey? Open the app info") }
    }
}

// ---------------------------------------------------------------- files

@Composable
internal fun FileGrid(state: SendUiState, onToggle: (DeviceFile) -> Unit) {
    val gridState = rememberLazyGridState()
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxSize()) {
        LazyVerticalGrid(
            state = gridState,
            columns = GridCells.Adaptive(96.dp),
            contentPadding = PaddingValues(horizontal = 20.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            modifier = Modifier.fillMaxSize(),
        ) {
            items(state.files, key = { it.uri }) { file ->
                val picked = file.uri in state.selected
                Column(Modifier.pressable({ onToggle(file) })) {
                    Box(Modifier.fillMaxWidth().aspectRatio(1f)) {
                        FileThumb(file.uri, file.mime, file.packageName, Modifier.fillMaxSize(), size = null)
                        if (picked) Box(Modifier.fillMaxSize().background(Accent.copy(alpha = 0.3f), RoundedCornerShape(12.dp)))
                        Tick(picked, Modifier.align(Alignment.TopEnd).padding(6.dp))
                    }
                    Text(file.name, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onBackground, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
                }
            }
        }
        ScrollJump(
            canGoUp = gridState.canScrollBackward,
            canGoDown = gridState.canScrollForward,
            onUp = { scope.launch { gridState.animateScrollToItem(0) } },
            onDown = { scope.launch { gridState.animateScrollToItem(gridState.layoutInfo.totalItemsCount - 1) } },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
        )
    }
}

@Composable
internal fun FileList(state: SendUiState, onToggle: (DeviceFile) -> Unit) {
    val context = LocalContext.current
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxSize()) {
        LazyColumn(state = listState, contentPadding = PaddingValues(horizontal = 20.dp, vertical = 4.dp), modifier = Modifier.fillMaxSize()) {
            items(state.files, key = { it.uri }) { file ->
                val picked = file.uri in state.selected
                Row(
                    Modifier
                        .fillMaxWidth()
                        .padding(bottom = 10.dp)
                        .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(16.dp))
                        .pressable({ onToggle(file) })
                        .padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FileThumb(file.uri, file.mime, file.packageName, size = 48.dp)
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(file.name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        val date = DateUtils.formatDateTime(context, file.modifiedMs, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH)
                        Text("${formatBytes(file.sizeBytes)} · $date", style = MaterialTheme.typography.labelMedium)
                    }
                    Tick(picked)
                }
            }
        }
        ScrollJump(
            canGoUp = listState.canScrollBackward,
            canGoDown = listState.canScrollForward,
            onUp = { scope.launch { listState.animateScrollToItem(0) } },
            onDown = { scope.launch { listState.animateScrollToItem(listState.layoutInfo.totalItemsCount - 1) } },
            modifier = Modifier.align(Alignment.BottomEnd).padding(16.dp),
        )
    }
}

/** The round mark that shows whether a file is ticked. */
@Composable
private fun Tick(picked: Boolean, modifier: Modifier = Modifier) {
    Box(
        modifier.size(24.dp).background(if (picked) Accent else Color.White.copy(alpha = 0.85f), CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        if (picked) Icon(Icons.Filled.Check, contentDescription = "Selected", tint = Color.White, modifier = Modifier.size(15.dp))
    }
}
